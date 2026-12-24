/** Small physical sounds, synthesised once: no files to load. */
export type Tap = "paper" | "wood" | "key" | "bell" | "slide";

let context: AudioContext | undefined;
let bank: Record<Tap, AudioBuffer> | undefined;

function render(seconds: number, sample: (t: number, noise: number) => number): AudioBuffer {
  const rate = context!.sampleRate;
  const buffer = context!.createBuffer(1, Math.floor(seconds * rate), rate);
  const data = buffer.getChannelData(0);
  for (let i = 0; i < data.length; i++) {
    const t = i / rate;
    data[i] =
      sample(t, Math.random() * 2 - 1) *
      Math.min(1, t / 0.0015) *
      Math.min(1, (seconds - t) / 0.01);
  }
  return buffer;
}

const TAU = Math.PI * 2;

export function setAudio(next: AudioContext): void {
  context = next;
  bank = {
    paper: render(0.07, (t, noise) => noise * Math.exp(-t * 60) * 0.5),
    wood: render(
      0.12,
      (t, noise) =>
        (Math.sin(TAU * 240 * t) * Math.exp(-t * 45) + noise * Math.exp(-t * 400) * 0.6) * 0.7,
    ),
    key: render(
      0.06,
      (t, noise) =>
        (Math.sin(TAU * 520 * t) * Math.exp(-t * 110) + noise * Math.exp(-t * 500) * 0.5) * 0.6,
    ),
    bell: render(
      1.4,
      (t) =>
        (Math.sin(TAU * 1318 * t) +
          0.5 * Math.sin(TAU * 1975 * t) +
          0.25 * Math.sin(TAU * 3322 * t)) *
        Math.exp(-t * 3.2) *
        0.35,
    ),
    slide: render(0.35, (t, noise) => noise * Math.sin((Math.PI * t) / 0.35) * 0.07),
  };
}

export function tap(kind: Tap, gain = 0.5, rate = 1): void {
  if (!context || !bank) return;
  const source = context.createBufferSource();
  const level = context.createGain();
  source.buffer = bank[kind];
  source.playbackRate.value = rate * (0.96 + Math.random() * 0.08);
  level.gain.value = gain;
  source.connect(level).connect(context.destination);
  source.start();
}
