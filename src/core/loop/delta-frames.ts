import type { LoopEvent } from "./types";

/** One display frame: more text updates per second than this are invisible and only cost CPU. */
export const DELTA_FRAME_MS = 16;

type DeltaType = "message.delta" | "reasoning.delta";

/**
 * Coalesces text and reasoning deltas into display frames. The first delta after a quiet frame
 * leaves at once, so the first token is never delayed; deltas arriving inside the frame merge
 * into one event. Every other event flushes the pending text first, so event order is unchanged.
 */
export class DeltaFrames {
  readonly #emit: (event: LoopEvent) => void;
  readonly #frameMs: number;
  readonly #now: () => number;
  #pendingType: DeltaType | undefined;
  #pendingText = "";
  #timer: ReturnType<typeof setTimeout> | undefined;
  #lastFlush = Number.NEGATIVE_INFINITY;

  constructor(
    emit: (event: LoopEvent) => void,
    frameMs: number = DELTA_FRAME_MS,
    now: () => number = () => performance.now(),
  ) {
    this.#emit = emit;
    this.#frameMs = frameMs;
    this.#now = now;
  }

  readonly push = (event: LoopEvent): void => {
    if (event.type !== "message.delta" && event.type !== "reasoning.delta") {
      this.flush();
      this.#emit(event);
      return;
    }
    if (this.#pendingType !== undefined && this.#pendingType !== event.type) this.flush();
    const now = this.#now();
    if (this.#pendingType === undefined && now - this.#lastFlush >= this.#frameMs) {
      this.#lastFlush = now;
      this.#emit(event);
      return;
    }
    this.#pendingType = event.type;
    this.#pendingText += event.text;
    this.#timer ??= setTimeout(
      () => {
        this.#timer = undefined;
        this.flush();
      },
      Math.max(0, this.#frameMs - (now - this.#lastFlush)),
    );
  };

  flush(): void {
    if (this.#timer !== undefined) {
      clearTimeout(this.#timer);
      this.#timer = undefined;
    }
    const type = this.#pendingType;
    if (type === undefined) return;
    const text = this.#pendingText;
    this.#pendingType = undefined;
    this.#pendingText = "";
    this.#lastFlush = this.#now();
    this.#emit({ type, text });
  }
}
