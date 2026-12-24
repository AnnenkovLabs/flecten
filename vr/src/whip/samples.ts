import { seeded } from "../games/random";

/** The sounds of the whip: recorded slaps, and short synthesised layers for the tails and the air. */
const TAU = Math.PI * 2;

export interface Samples {
  /** Real slaps, cut from one recording. Empty until they are loaded. */
  slaps: AudioBuffer[];
  /** One tail landing. */
  grain: AudioBuffer[];
  snap: AudioBuffer[];
  noise: AudioBuffer;
  room: AudioBuffer;
}

/** A band-pass whose centre may move while it runs (state variable filter). */
function band(rate: number): (x: number, hertz: number, q: number) => number {
  let low = 0,
    mid = 0;
  return (x, hertz, q) => {
    const f = 2 * Math.sin((Math.PI * Math.min(hertz, rate / 6)) / rate);
    low += f * mid;
    mid += f * (x - low - mid / q);
    return mid;
  };
}

function make(
  context: BaseAudioContext,
  seconds: number,
  peak: number,
  sample: (t: number) => number,
): AudioBuffer {
  const rate = context.sampleRate;
  const buffer = context.createBuffer(1, Math.ceil(seconds * rate), rate);
  const data = buffer.getChannelData(0);
  let top = 0;
  for (let i = 0; i < data.length; i++) {
    const t = i / rate;
    // Half a millisecond up, a few down at the end: no clicks, and the hit stays sharp.
    data[i] = sample(t) * Math.min(1, t / 0.0005) * Math.min(1, (seconds - t) / 0.008);
    top = Math.max(top, Math.abs(data[i]!));
  }
  for (let i = 0; i < data.length; i++) data[i] = (data[i]! * peak) / (top || 1);
  return buffer;
}

/** Eight slaps lie in the file a quarter of a second apart. */
async function loadSlaps(context: BaseAudioContext, into: AudioBuffer[]): Promise<void> {
  const file = await fetch(new URL("./slaps.ogg", import.meta.url));
  const all = await context.decodeAudioData(await file.arrayBuffer());
  const step = Math.round(all.sampleRate / 4);
  for (let from = 0; from + step <= all.length + 64; from += step) {
    const one = context.createBuffer(1, step, all.sampleRate);
    one.copyToChannel(all.getChannelData(0).subarray(from, from + step), 0);
    into.push(one);
  }
}

export function createSamples(context: BaseAudioContext): Samples {
  const slaps: AudioBuffer[] = [];
  void loadSlaps(context, slaps);
  const rate = context.sampleRate;
  const random = seeded(5);
  const noise = (): number => random() * 2 - 1;
  const between = (from: number, to: number): number => from + (to - from) * random();

  /** One wet leather slap of one tail: a click, a bright band and a squelch that sweeps down. */
  const grain = Array.from({ length: 12 }, () => {
    const centre = between(1700, 3900),
      sweep = between(2800, 4800),
      decay = between(110, 290);
    const bright = band(rate),
      wet = band(rate);
    return make(context, 0.06, 0.9, (t) => {
      const n = noise();
      return (
        bright(n, centre, 1.1) * Math.exp(-t * decay) +
        wet(n, 900 + sweep * Math.exp(-t * 180), 4.5) * Math.exp(-t * 85) * 0.6 +
        (t < 0.0012 ? n * 0.7 : 0)
      );
    });
  });

  /** A dry crack of the tips in the air. */
  const snap = Array.from({ length: 3 }, () => {
    const air = band(rate),
      ping = between(1900, 2700);
    return make(context, 0.05, 0.9, (t) => {
      const n = noise();
      return (
        (n - air(n, 900, 0.8) * 0.8) * Math.exp(-t * 520) +
        Math.sin(TAU * ping * t) * Math.exp(-t * 210) * 0.3 +
        (t > 0.004 ? n * Math.exp(-(t - 0.004) * 700) * 0.5 : 0)
      );
    });
  });

  const loop = context.createBuffer(1, rate, rate);
  const hiss = loop.getChannelData(0);
  for (let i = 0; i < hiss.length; i++) hiss[i] = noise();

  /** A small warm room: three early reflections and a short dull tail. */
  const room = context.createBuffer(2, Math.ceil(rate * 0.24), rate);
  for (let channel = 0; channel < 2; channel++) {
    const data = room.getChannelData(channel);
    let soft = 0;
    for (let i = 0; i < data.length; i++) {
      soft += (noise() - soft) * 0.22;
      data[i] = i > rate * 0.006 ? soft * Math.exp((-i / rate) * 24) * 0.6 : 0;
    }
    for (const [at, level] of [
      [0.0072, 0.8],
      [0.0128, 0.55],
      [0.0193, 0.4],
    ] as const)
      data[Math.floor((at + channel * 0.0011) * rate)] = level;
  }
  return {
    slaps,
    grain,
    snap,
    noise: loop,
    room,
  };
}
