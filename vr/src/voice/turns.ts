/** Where a person's sentence begins and ends, from per-frame speech probability. Frames are 32 ms at 16 kHz. */
export const FRAME = 512;
const FRAME_MS = 32;
const PRE_ROLL = Math.round(300 / FRAME_MS);
const CONFIRM = Math.round(200 / FRAME_MS);
const LONGEST = Math.round(75000 / FRAME_MS);

export type Turn =
  | { type: "started" }
  /** 200 ms of real speech: the teammate must stop now. */
  | { type: "confirmed" }
  | { type: "cancelled" }
  | { type: "ended"; audio: Float32Array };

export interface Turns {
  push(frame: Float32Array, probability: number, mateSpeaking: boolean): void;
  /** Breathing hard after a round: be slower to start and to finish. */
  winded(seconds: number): void;
  reset(): void;
}

const loudness = (frame: Float32Array): number => {
  let sum = 0;
  for (const sample of frame) sum += sample * sample;
  return Math.sqrt(sum / frame.length);
};

export function createTurns(emit: (turn: Turn) => void): Turns {
  let ring: Float32Array[] = [];
  let spoken: Float32Array[] | undefined;
  let voiced = 0;
  let silent = 0;
  let windedFrames = 0;
  // What is left of the teammate's own voice after echo cancellation.
  let echo = 0.005;

  function end(): void {
    const frames = spoken!;
    spoken = undefined;
    if (voiced < CONFIRM) {
      emit({ type: "cancelled" });
      return;
    }
    const audio = new Float32Array(frames.length * FRAME);
    frames.forEach((frame, index) => {
      audio.set(frame, index * FRAME);
    });
    emit({ type: "ended", audio });
  }

  return {
    push(frame, probability, mateSpeaking) {
      const winded = windedFrames > 0;
      if (winded) windedFrames--;
      const level = loudness(frame);
      // While the teammate talks, only a voice clearly above its echo counts.
      const loud = !mateSpeaking || level > Math.max(0.02, echo * 2.5);
      if (!spoken) {
        ring.push(frame);
        if (ring.length > PRE_ROLL + 1) ring.shift();
        if (loud && probability > (winded ? 0.75 : mateSpeaking ? 0.6 : 0.5)) {
          spoken = ring;
          ring = [];
          voiced = 1;
          silent = 0;
          emit({ type: "started" });
        } else if (mateSpeaking) echo += (level - echo) * 0.05;
        return;
      }
      spoken.push(frame);
      if (probability > (winded ? 0.5 : 0.3) && loud) {
        silent = 0;
        if (++voiced === CONFIRM) emit({ type: "confirmed" });
      } else silent++;
      if (silent * FRAME_MS >= (winded ? 900 : 600) || spoken.length >= LONGEST) end();
    },
    winded(seconds) {
      windedFrames = Math.round((seconds * 1000) / FRAME_MS);
    },
    reset() {
      spoken = undefined;
      ring = [];
    },
  };
}
