// What sings over the music: a small glass pluck with a bell on top.
import { hertz, oscillator, RATE, sound, svf, TAU } from "./dsp";

export type Voice = "pluck" | "bell";

function pluck(context: BaseAudioContext, midi: number): AudioBuffer {
  const f = hertz(midi);
  return sound(context, 0.7, 2, (left, right) => {
    [left, right].forEach((data, side) => {
      const wave = oscillator(f * (side ? 1.004 : 0.996), side * 0.4);
      const low = svf("low", 6000, 1.4);
      for (let i = 0; i < data.length; i++) {
        const t = i / RATE;
        const body =
          Math.sin(TAU * f * t) * 0.8 + Math.sin(TAU * f * 4 * t) * 0.2 * Math.exp(-t * 30);
        data[i] =
          (low(wave(), 500 + 5500 * Math.exp(-t * 22)) * 0.7 + body) *
          Math.min(1, t / 0.003) *
          Math.exp(-t * 7);
      }
    });
  });
}

/** A glassy FM bell; the two ears hear it a hair apart. */
function bell(context: BaseAudioContext, midi: number): AudioBuffer {
  const f = hertz(midi);
  return sound(context, 1.4, 2, (left, right) => {
    [left, right].forEach((data, side) => {
      const own = f * (side ? 1.0025 : 0.9975);
      for (let i = 0; i < data.length; i++) {
        const t = i / RATE;
        const index = 2.2 * Math.exp(-t * 7) + 0.25;
        data[i] =
          Math.sin(TAU * own * t + index * Math.sin(TAU * own * 3.5 * t)) *
          Math.min(1, t / 0.002) *
          Math.exp(-t * 3.6);
      }
    });
  });
}

export const VOICES: Record<Voice, (context: BaseAudioContext, midi: number) => AudioBuffer> = {
  pluck,
  bell,
};

/** Pitched sounds are rendered every four semitones and re-pitched by two at most. */
export const baseOf = (midi: number): number => Math.round(midi / 4) * 4;
