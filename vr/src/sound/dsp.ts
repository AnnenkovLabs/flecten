// The few building blocks every synthesized sound is made of, and the lazy store that keeps the results.

export const RATE = 44100;
export const TAU = Math.PI * 2;
export const hertz = (midi: number): number => 440 * 2 ** ((midi - 69) / 12);

/** Seeded white noise, so an offline render sounds like the headset. */
export function noise(seed = 12345): () => number {
  let state = seed >>> 0;
  return () => {
    state = (Math.imul(state, 1103515245) + 12345) >>> 0;
    return state / 2147483648 - 1;
  };
}

/** State variable filter; pass `at` to move its frequency while it runs. */
export function svf(
  mode: "low" | "band" | "high",
  cutoff: number,
  q = 0.7,
): (x: number, at?: number) => number {
  const k = 1 / q;
  let g = Math.tan((Math.PI * Math.min(cutoff, 18000)) / RATE);
  let a = 1 / (1 + g * (g + k));
  let tuned = cutoff;
  let one = 0;
  let two = 0;
  return (x, at = tuned) => {
    // Retuning costs a tangent: only when it moved by about a sixth of a tone.
    if (Math.abs(at - tuned) > tuned * 0.02) {
      tuned = at;
      g = Math.tan((Math.PI * Math.min(at, 18000)) / RATE);
      a = 1 / (1 + g * (g + k));
    }
    const v1 = a * (one + g * (x - two));
    const v2 = two + g * v1;
    one = 2 * v1 - one;
    two = 2 * v2 - two;
    return mode === "low" ? v2 : mode === "band" ? v1 * k : x - k * v1 - v2;
  };
}

/** What to take off a naive sawtooth at phase `p` so that its jump does not alias. */
export function blep(p: number, step: number): number {
  if (p < step) {
    const t = p / step;
    return t + t - t * t - 1;
  }
  if (p > 1 - step) {
    const t = (p - 1) / step;
    return t * t + t + t + 1;
  }
  return 0;
}

/** A sawtooth without the worst of its aliasing, or a pulse of the given width. */
export function oscillator(frequency: number, start = 0): (width?: number) => number {
  const step = frequency / RATE;
  let phase = start % 1;
  return (width) => {
    phase += step;
    if (phase >= 1) phase -= 1;
    const saw = 2 * phase - 1 - blep(phase, step);
    if (width === undefined) return saw;
    let other = phase + width;
    if (other >= 1) other -= 1;
    return saw - (2 * other - 1 - blep(other, step));
  };
}

/** Fills a buffer, fades its edges against clicks and scales its loudest sample to `peak`. */
export function sound(
  context: BaseAudioContext,
  seconds: number,
  channels: 1 | 2,
  fill: (left: Float32Array, right: Float32Array) => void,
  peak = 0.8,
): AudioBuffer {
  const length = Math.ceil(seconds * RATE);
  const buffer = context.createBuffer(channels, length, RATE);
  const left = buffer.getChannelData(0);
  const right = channels === 2 ? buffer.getChannelData(1) : left;
  fill(left, right);
  let loudest = 1e-9;
  for (let i = 0; i < length; i++)
    loudest = Math.max(loudest, Math.abs(left[i]!), Math.abs(right[i]!));
  const rise = RATE * 0.001;
  const fall = RATE * Math.min(0.03, seconds / 3);
  for (let c = 0; c < channels; c++) {
    const data = c ? right : left;
    for (let i = 0; i < length; i++)
      data[i] = (data[i]! / loudest) * peak * Math.min(1, i / rise, (length - 1 - i) / fall);
  }
  return buffer;
}

/** A mono or stereo sound given sample by sample. */
export function render(
  context: BaseAudioContext,
  seconds: number,
  sample: (t: number, white: number) => number,
  peak = 0.8,
  seed = 12345,
): AudioBuffer {
  const white = noise(seed);
  return sound(
    context,
    seconds,
    1,
    (data) => {
      for (let i = 0; i < data.length; i++) data[i] = sample(i / RATE, white());
    },
    peak,
  );
}

export interface Store {
  /** Renders on first use; later calls answer from memory. */
  get(key: string, make: () => AudioBuffer): AudioBuffer;
  /** Renders these one per task, so the page never stalls for more than one sound. */
  prefill(list: ReadonlyArray<readonly [key: string, make: () => AudioBuffer]>): void;
}

export function createStore(): Store {
  const buffers = new Map<string, AudioBuffer>();
  const get = (key: string, make: () => AudioBuffer): AudioBuffer => {
    let buffer = buffers.get(key);
    if (!buffer) {
      buffer = make();
      buffers.set(key, buffer);
    }
    return buffer;
  };
  return {
    get,
    prefill(list) {
      let next = 0;
      const step = (): void => {
        while (next < list.length && buffers.has(list[next]![0])) next++;
        const entry = list[next++];
        if (!entry) return;
        get(entry[0], entry[1]);
        setTimeout(step, 4);
      };
      setTimeout(step, 0);
    },
  };
}
