import type { ProcessOutputLog } from "../../terminal/output-log";

const MAX_COLLECT = 2 * 1024 * 1024;
const MAX_HEAD_COLLECT = 1024 * 1024;
const MAX_TAIL_COLLECT = 1024 * 1024;

export interface OutputCollector {
  headBytes: number;
  headChunks: Uint8Array[];
  tailBytes: number;
  tailChunks: Uint8Array[];
  omittedBytes: number;
  truncated: boolean;
}

export function createCollector(): OutputCollector {
  return {
    headBytes: 0,
    headChunks: [],
    tailBytes: 0,
    tailChunks: [],
    omittedBytes: 0,
    truncated: false,
  };
}

export function finalizeCollector(state: OutputCollector): string {
  const decoder = new TextDecoder();
  if (!state.truncated) {
    return decoder.decode(Buffer.concat(state.headChunks));
  }
  const head = decoder.decode(Buffer.concat(state.headChunks));
  const tail = decoder.decode(Buffer.concat(state.tailChunks));
  const omittedKb = Math.max(1, Math.round(state.omittedBytes / 1024));
  return `${head}\n[... ${omittedKb} KiB of middle output omitted; tail preserved below ...]\n${tail}`;
}

/** Keeps both the first 1 MiB (head) and rolling last 1 MiB (tail) so late errors are never lost. */
export function startCollector(
  stream: ReadableStream<Uint8Array>,
  state: OutputCollector,
  log: ProcessOutputLog | undefined,
  channel: "stdout" | "stderr",
): { done: Promise<void>; cancel: () => void } {
  const reader = stream.getReader();
  const decoder = new TextDecoder();
  const done = (async () => {
    try {
      while (true) {
        const { value: chunk, done: eof } = await reader.read();
        if (eof) break;
        await log?.write(decoder.decode(chunk, { stream: true }), channel);
        let rest: Uint8Array = chunk;
        if (!state.truncated && state.headBytes < MAX_HEAD_COLLECT) {
          const take = Math.min(rest.length, MAX_HEAD_COLLECT - state.headBytes);
          state.headChunks.push(rest.subarray(0, take));
          state.headBytes += take;
          rest = rest.subarray(take);
          if (rest.length === 0) continue;
        }
        if (!state.truncated && state.headBytes + state.tailBytes + rest.length <= MAX_COLLECT) {
          state.headChunks.push(rest);
          state.headBytes += rest.length;
          continue;
        }
        state.truncated = true;
        if (rest.length >= MAX_TAIL_COLLECT) {
          state.omittedBytes += state.tailBytes + (rest.length - MAX_TAIL_COLLECT);
          state.tailChunks = [rest.subarray(rest.length - MAX_TAIL_COLLECT)];
          state.tailBytes = MAX_TAIL_COLLECT;
          continue;
        }
        state.tailChunks.push(rest);
        state.tailBytes += rest.length;
        while (state.tailBytes > MAX_TAIL_COLLECT && state.tailChunks.length > 0) {
          const oldest = state.tailChunks[0];
          if (!oldest) break;
          const excess = state.tailBytes - MAX_TAIL_COLLECT;
          if (oldest.length <= excess) {
            state.tailChunks.shift();
            state.tailBytes -= oldest.length;
            state.omittedBytes += oldest.length;
          } else {
            state.tailChunks[0] = oldest.subarray(excess);
            state.tailBytes -= excess;
            state.omittedBytes += excess;
          }
        }
      }
      await log?.write(decoder.decode(), channel);
    } catch {
      // Pipe cancelled or closed after process exit.
    } finally {
      reader.releaseLock();
    }
  })();
  return {
    done,
    cancel: () => {
      void reader.cancel().catch(() => undefined);
    },
  };
}
