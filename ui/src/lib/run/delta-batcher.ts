import type { RunSource } from "./thread-segments";

export interface DeltaSink {
  messageDelta(text: string, timestamp?: number): void;
  reasoningDelta(source: RunSource, text: string, timestamp?: number): void;
  toolOutput(callId: string, text: string): void;
  subagentMessageDelta(id: string, text: string, timestamp?: number): void;
  subagentReasoningDelta(id: string, text: string, timestamp?: number): void;
  subagentToolOutput(id: string, callId: string, text: string): void;
  syncSubagents(ids: Iterable<string>): void;
}

interface TextChunk {
  text: string;
  timestamp?: number | undefined;
}

interface SubagentBuffer {
  message: TextChunk | null;
  reasoning: TextChunk | null;
  toolOutputs: Map<string, string>;
}

const FALLBACK_FRAME_MS = 16;

type FrameHandle =
  | { kind: "raf"; id: number }
  | { kind: "timer"; id: ReturnType<typeof setTimeout> };

/**
 * Leading-edge + RAF-coalesced batcher for high-frequency streaming deltas.
 * First delta renders immediately (zero TTFT overhead); subsequent deltas in the
 * same frame coalesce into one mutation per animation frame, and terminal events
 * flush synchronously before applying.
 */
export class DeltaBatcher {
  readonly #sink: DeltaSink;
  #frame: FrameHandle | null = null;
  #mainMessage: TextChunk | null = null;
  #mainReasoning: TextChunk | null = null;
  #workerReasoning: TextChunk | null = null;
  #toolOutputs = new Map<string, string>();
  #subagents = new Map<string, SubagentBuffer>();
  #dirtySubagents = new Set<string>();

  constructor(sink: DeltaSink) {
    this.#sink = sink;
  }

  get hasPending(): boolean {
    return (
      this.#mainMessage !== null ||
      this.#mainReasoning !== null ||
      this.#workerReasoning !== null ||
      this.#toolOutputs.size > 0 ||
      this.#subagents.size > 0 ||
      this.#dirtySubagents.size > 0
    );
  }

  messageDelta(text: string, timestamp?: number): void {
    if (this.#mainReasoning !== null) this.#flushMain();
    if (!this.#frame) {
      this.#sink.messageDelta(text, timestamp);
      this.#schedule();
      return;
    }
    this.#mainMessage = appendChunk(this.#mainMessage, text, timestamp);
  }

  reasoningDelta(source: RunSource, text: string, timestamp?: number): void {
    if (source === "main" && this.#mainMessage !== null) this.#flushMain();
    if (!this.#frame) {
      this.#sink.reasoningDelta(source, text, timestamp);
      this.#schedule();
      return;
    }
    if (source === "main") {
      this.#mainReasoning = appendChunk(this.#mainReasoning, text, timestamp);
    } else {
      this.#workerReasoning = appendChunk(this.#workerReasoning, text, timestamp);
    }
  }

  toolOutput(callId: string, text: string): void {
    if (!this.#frame) {
      this.#sink.toolOutput(callId, text);
      this.#schedule();
      return;
    }
    this.#toolOutputs.set(callId, (this.#toolOutputs.get(callId) ?? "") + text);
  }

  subagentMessageDelta(id: string, text: string, timestamp?: number): void {
    const existing = this.#subagents.get(id);
    if (existing?.reasoning) this.#flushSubagent(id, existing);
    if (!this.#frame) {
      this.#sink.subagentMessageDelta(id, text, timestamp);
      this.#schedule();
      return;
    }
    const buf = this.#subagentBuffer(id);
    buf.message = appendChunk(buf.message, text, timestamp);
  }

  subagentReasoningDelta(id: string, text: string, timestamp?: number): void {
    const existing = this.#subagents.get(id);
    if (existing?.message) this.#flushSubagent(id, existing);
    if (!this.#frame) {
      this.#sink.subagentReasoningDelta(id, text, timestamp);
      this.#schedule();
      return;
    }
    const buf = this.#subagentBuffer(id);
    buf.reasoning = appendChunk(buf.reasoning, text, timestamp);
  }

  subagentToolOutput(id: string, callId: string, text: string): void {
    if (!this.#frame) {
      this.#sink.subagentToolOutput(id, callId, text);
      this.#schedule();
      return;
    }
    const buf = this.#subagentBuffer(id);
    buf.toolOutputs.set(callId, (buf.toolOutputs.get(callId) ?? "") + text);
  }

  markSubagentDirty(id: string): void {
    this.#dirtySubagents.add(id);
    if (!this.#frame) this.#schedule();
  }

  /** Synchronously applies all buffered deltas and resets frame cooldown. */
  flush(): void {
    this.#cancelFrame();
    this.#drain();
  }

  /** Drops any pending deltas and cancels any scheduled frame (used on reset). */
  clear(): void {
    this.#cancelFrame();
    this.#mainMessage = null;
    this.#mainReasoning = null;
    this.#workerReasoning = null;
    this.#toolOutputs.clear();
    this.#subagents.clear();
    this.#dirtySubagents.clear();
  }

  #subagentBuffer(id: string): SubagentBuffer {
    let buf = this.#subagents.get(id);
    if (!buf) {
      buf = { message: null, reasoning: null, toolOutputs: new Map() };
      this.#subagents.set(id, buf);
    }
    return buf;
  }

  #flushMain(): void {
    if (this.#mainReasoning !== null) {
      const chunk = this.#mainReasoning;
      this.#mainReasoning = null;
      this.#sink.reasoningDelta("main", chunk.text, chunk.timestamp);
    }
    if (this.#mainMessage !== null) {
      const chunk = this.#mainMessage;
      this.#mainMessage = null;
      this.#sink.messageDelta(chunk.text, chunk.timestamp);
    }
  }

  #flushSubagent(id: string, buf: SubagentBuffer): void {
    if (buf.reasoning !== null) {
      const chunk = buf.reasoning;
      buf.reasoning = null;
      this.#sink.subagentReasoningDelta(id, chunk.text, chunk.timestamp);
    }
    if (buf.message !== null) {
      const chunk = buf.message;
      buf.message = null;
      this.#sink.subagentMessageDelta(id, chunk.text, chunk.timestamp);
    }
    if (buf.toolOutputs.size > 0) {
      const outputs = [...buf.toolOutputs.entries()];
      buf.toolOutputs.clear();
      for (const [callId, text] of outputs) this.#sink.subagentToolOutput(id, callId, text);
    }
  }

  #drain(): boolean {
    if (!this.hasPending) return false;
    this.#flushMain();
    if (this.#workerReasoning !== null) {
      const chunk = this.#workerReasoning;
      this.#workerReasoning = null;
      this.#sink.reasoningDelta("worker", chunk.text, chunk.timestamp);
    }
    if (this.#toolOutputs.size > 0) {
      const outputs = [...this.#toolOutputs.entries()];
      this.#toolOutputs.clear();
      for (const [callId, text] of outputs) this.#sink.toolOutput(callId, text);
    }
    if (this.#subagents.size > 0) {
      const entries = [...this.#subagents.entries()];
      this.#subagents.clear();
      for (const [id, buf] of entries) this.#flushSubagent(id, buf);
    }
    if (this.#dirtySubagents.size > 0) {
      const ids = [...this.#dirtySubagents];
      this.#dirtySubagents.clear();
      this.#sink.syncSubagents(ids);
    }
    return true;
  }

  #schedule(): void {
    if (this.#frame) return;
    const onFrame = () => {
      this.#frame = null;
      // Stay in cooldown for one quiet frame so sustained streams emit at most once per frame.
      if (this.#drain()) this.#schedule();
    };
    if (typeof globalThis.requestAnimationFrame === "function") {
      this.#frame = { kind: "raf", id: globalThis.requestAnimationFrame(onFrame) };
    } else {
      this.#frame = { kind: "timer", id: setTimeout(onFrame, FALLBACK_FRAME_MS) };
    }
  }

  #cancelFrame(): void {
    const handle = this.#frame;
    if (!handle) return;
    this.#frame = null;
    if (handle.kind === "raf") {
      globalThis.cancelAnimationFrame?.(handle.id);
    } else {
      clearTimeout(handle.id);
    }
  }
}

function appendChunk(existing: TextChunk | null, text: string, timestamp?: number): TextChunk {
  if (!existing) return { text, timestamp };
  existing.text += text;
  if (timestamp !== undefined) existing.timestamp = timestamp;
  return existing;
}

export function tryBatchSubagentDelta(
  batcher: DeltaBatcher,
  envelope: {
    type: "subagent.event";
    id: string;
    event: { type: string; text?: string; callId?: string; image?: unknown };
  },
  timestamp?: number,
): boolean {
  const inner = envelope.event;
  if (inner.type === "message.delta" && typeof inner.text === "string") {
    batcher.subagentMessageDelta(envelope.id, inner.text, timestamp);
    return true;
  }
  if (inner.type === "reasoning.delta" && typeof inner.text === "string") {
    batcher.subagentReasoningDelta(envelope.id, inner.text, timestamp);
    return true;
  }
  if (
    inner.type === "tool.output" &&
    !inner.image &&
    typeof inner.callId === "string" &&
    typeof inner.text === "string"
  ) {
    batcher.subagentToolOutput(envelope.id, inner.callId, inner.text);
    return true;
  }
  return false;
}

export function tryBatchMainDelta(
  batcher: DeltaBatcher,
  event: {
    type: string;
    text?: string;
    callId?: string;
    image?: unknown;
    id?: string;
    timestamp?: number;
    event?: { type: string; text?: string; callId?: string; image?: unknown };
  },
  onLive: (label: "Writing" | "Thinking") => void,
): boolean {
  if (event.type === "message.delta" && typeof event.text === "string") {
    batcher.messageDelta(event.text, event.timestamp);
    onLive("Writing");
    return true;
  }
  if (event.type === "reasoning.delta" && typeof event.text === "string") {
    batcher.reasoningDelta("main", event.text, event.timestamp);
    onLive("Thinking");
    return true;
  }
  if (
    event.type === "tool.output" &&
    !event.image &&
    typeof event.callId === "string" &&
    typeof event.text === "string"
  ) {
    batcher.toolOutput(event.callId, event.text);
    return true;
  }
  if (event.type === "subagent.event" && typeof event.id === "string" && event.event) {
    return tryBatchSubagentDelta(
      batcher,
      { type: "subagent.event", id: event.id, event: event.event },
      event.timestamp,
    );
  }
  return false;
}

export function tryBatchWorkerDelta(
  batcher: DeltaBatcher,
  inner: { type: string; text?: string; callId?: string; image?: unknown },
  timestamp: number | undefined,
  workerRunning: boolean,
  onThinking: () => void,
): boolean {
  if (!workerRunning) return false;
  if (inner.type === "reasoning.delta" && typeof inner.text === "string") {
    onThinking();
    batcher.reasoningDelta("worker", inner.text, timestamp);
    return true;
  }
  if (
    inner.type === "tool.output" &&
    !inner.image &&
    typeof inner.callId === "string" &&
    typeof inner.text === "string"
  ) {
    batcher.toolOutput(inner.callId, inner.text);
    return true;
  }
  return false;
}

export function createViewDeltaBatcher(
  thread: {
    appendText(text: string, timestamp?: number): void;
    reasoningDelta(text: string, timestamp?: number, source?: RunSource): void;
    toolOutput(callId: string, text: string): void;
  },
  subagents: {
    byId(id: string):
      | {
          thread: {
            appendText(t: string, ts?: number): void;
            reasoningDelta(t: string, ts?: number): void;
            toolOutput(c: string, t: string): void;
          };
        }
      | undefined;
  },
  syncSubagents: (ids: Iterable<string>) => void,
): DeltaBatcher {
  return new DeltaBatcher({
    messageDelta: (text, ts) => thread.appendText(text, ts),
    reasoningDelta: (source, text, ts) => thread.reasoningDelta(text, ts, source),
    toolOutput: (callId, text) => thread.toolOutput(callId, text),
    subagentMessageDelta: (id, text, ts) => subagents.byId(id)?.thread.appendText(text, ts),
    subagentReasoningDelta: (id, text, ts) => subagents.byId(id)?.thread.reasoningDelta(text, ts),
    subagentToolOutput: (id, callId, text) => subagents.byId(id)?.thread.toolOutput(callId, text),
    syncSubagents,
  });
}
