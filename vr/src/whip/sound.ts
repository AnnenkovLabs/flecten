import type { Vector3 } from "three";
import { seeded } from "../games/random";
import { createSamples } from "./samples";

/** The whip's voice: layers put together at the moment of each contact, never one fixed sample. */
export interface Sound {
  /** One tail lands, `delay` seconds from now, at `speed` metres per second. */
  grain(delay: number, speed: number): void;
  /** The mass of the whip arrives. `strength` 0 is a flick, 1 a full blow. */
  blow(at: { x: number; y: number; z: number }, strength: number, delay?: number): void;
  crack(at: { x: number; y: number; z: number }, speed: number, delay?: number): void;
  /** The tails moving through the air. */
  air(at: Vector3, speed: number, delay?: number): void;
}

/** Linear to 0.6, then rounding off to 0.83: nothing passes -1.5 dBFS. */
function ceiling(): Float32Array<ArrayBuffer> {
  const curve = new Float32Array(2049);
  for (let i = 0; i < curve.length; i++) {
    const x = i / 1024 - 1,
      a = Math.abs(x);
    curve[i] = Math.sign(x) * (a < 0.6 ? a : 0.6 + 0.23 * Math.tanh((a - 0.6) / 0.23));
  }
  return curve;
}

export function createSound(
  context: BaseAudioContext,
  output: AudioNode = context.destination,
): Sound {
  const samples = createSamples(context);
  const random = seeded(19);
  const between = (from: number, to: number): number => from + (to - from) * random();
  const pick = (list: AudioBuffer[]): AudioBuffer => list[Math.floor(random() * list.length)]!;

  const at = context.createPanner();
  at.panningModel = "HRTF";
  at.refDistance = 0.8;
  at.rolloffFactor = 0.8;
  // Everything is placed first and limited last, so the panner cannot push past the ceiling.
  const limit = context.createWaveShaper();
  limit.curve = ceiling();
  at.connect(limit).connect(output);

  // Hits: gentle saturation and a touch of the room.
  const bus = context.createGain();
  const warm = context.createWaveShaper();
  const curve = new Float32Array(1025);
  for (let i = 0; i < curve.length; i++) curve[i] = Math.tanh((i / 512 - 1) * 1.5) / Math.tanh(1.5);
  warm.curve = curve;
  warm.oversample = "2x";
  bus.gain.value = 0.8;
  const level = context.createGain();
  level.gain.value = 0.8;
  const reverb = context.createConvolver();
  reverb.buffer = samples.room;
  const wet = context.createGain();
  wet.gain.value = 0.2;
  bus.connect(warm).connect(level).connect(at);
  warm.connect(reverb).connect(wet).connect(at);

  // Air: looping noise through a band that follows the speed.
  const hiss = context.createBufferSource();
  hiss.buffer = samples.noise;
  hiss.loop = true;
  const tube = context.createBiquadFilter();
  tube.type = "bandpass";
  tube.Q.value = 1.1;
  const whoosh = context.createGain();
  whoosh.gain.value = 0;
  hiss.connect(tube).connect(whoosh).connect(at);
  hiss.start();

  function play(buffer: AudioBuffer, gain: number, rate: number, delay: number): void {
    const source = context.createBufferSource();
    const loud = context.createGain();
    source.buffer = buffer;
    source.playbackRate.value = rate;
    loud.gain.value = gain;
    source.connect(loud).connect(bus);
    source.start(context.currentTime + delay);
  }

  let blowing = 0;
  let quietUntil = 0;
  let last = 0;

  const place = (point: { x: number; y: number; z: number }, delay: number): void => {
    const when = context.currentTime + delay;
    at.positionX.setValueAtTime(point.x, when);
    at.positionY.setValueAtTime(point.y, when);
    at.positionZ.setValueAtTime(point.z, when);
  };

  return {
    grain(delay, speed) {
      const hard = Math.min(1, speed / 9);
      // Right after a blow the single tails only roughen its edge; loud, they smear one slap into many.
      const under = context.currentTime + delay < quietUntil ? 0.1 : 0.45;
      play(
        pick(samples.grain),
        under * (0.3 + hard ** 1.3) * between(0.6, 1.25),
        between(0.82, 1.22) * (0.85 + 0.25 * hard),
        delay,
      );
    },
    blow(point, strength, delay = 0) {
      place(point, delay);
      const s = Math.min(1, Math.max(0, strength));
      quietUntil = context.currentTime + delay + 0.25;
      if (!samples.slaps.length) return;
      // Never the same slap twice in a row.
      last = (last + 1 + Math.floor(random() * (samples.slaps.length - 1))) % samples.slaps.length;
      const when = context.currentTime + delay;
      const source = context.createBufferSource();
      source.buffer = samples.slaps[last]!;
      source.playbackRate.value = between(1.04, 1.1) - 0.1 * s;
      // A light one is duller as well as quieter.
      const dull = context.createBiquadFilter();
      dull.type = "lowpass";
      dull.frequency.value = 2200 + 12000 * s;
      const loud = context.createGain();
      loud.gain.value = 0.7 + 2.9 * s;
      source.connect(dull).connect(loud).connect(at);
      source.start(when);
    },
    crack(point, speed, delay = 0) {
      place(point, delay);
      play(pick(samples.snap), Math.min(0.9, speed / 16), between(0.85, 1.2), delay);
    },
    air(point, speed, delay = 0) {
      const fast = Math.max(0, speed - 1.2);
      const gain = Math.min(0.08, fast * fast * 0.0016);
      // Automation events only when there is something to hear change.
      if (Math.abs(gain - blowing) < 0.004) return;
      blowing = gain;
      const when = context.currentTime + delay;
      whoosh.gain.setTargetAtTime(gain, when, 0.025);
      tube.frequency.setTargetAtTime(350 + speed * 150, when, 0.03);
      if (gain > 0) place(point, delay);
    },
  };
}
