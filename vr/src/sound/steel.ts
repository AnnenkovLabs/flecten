// The sounds of things that are solid: an edge on ice, soft snow and old wood.
import { noise, RATE, render, svf, TAU } from "./dsp";

/** An edge tapping ice: a small hard click with a glassy ping. */
export function chip(context: BaseAudioContext): AudioBuffer {
  const bright = svf("high", 2600);
  return render(
    context,
    0.14,
    (t, n) =>
      bright(n) * Math.exp(-t * 70) +
      (Math.sin(TAU * 2740 * t) + 0.5 * Math.sin(TAU * 4310 * t)) * Math.exp(-t * 55) * 0.4,
    0.7,
  );
}

/** Something going into packed snow: a soft crunch of many small grains. */
export function puff(context: BaseAudioContext): AudioBuffer {
  const dull = svf("low", 1700);
  const grain = noise(909);
  let size = 0;
  return render(
    context,
    0.24,
    (t, n) => {
      if (Math.floor(t * 420) !== Math.floor((t - 1 / RATE) * 420)) size = Math.abs(grain()) ** 2;
      return dull(n) * (0.25 + 1.6 * size) * Math.min(1, t / 0.012) * Math.exp(-t * 18);
    },
    0.6,
    910,
  );
}

/** Old wood struck: a post of the deck's rope, or a thing landing on the planks. */
export function knock(context: BaseAudioContext): AudioBuffer {
  return render(
    context,
    0.18,
    (t, n) =>
      (Math.sin(TAU * 310 * t) + 0.6 * Math.sin(TAU * 874 * t) * Math.exp(-t * 20) + n * 0.15) *
      Math.exp(-t * 34),
    0.6,
  );
}

/** What goes on as long as two things rub: steel along steel, or an edge along the ice. */
export type Drag = "grind" | "scrape";

/** One second that joins its own beginning without a seam. */
function loop(context: BaseAudioContext, kind: Drag): AudioBuffer {
  const length = RATE;
  const join = Math.floor(RATE * 0.08);
  const white = noise(kind === "grind" ? 505 : 506);
  const grain = noise(507);
  const bands =
    kind === "grind"
      ? [svf("band", 3150, 9), svf("band", 5380, 12), svf("band", 7900, 8)]
      : [svf("high", 3200), svf("band", 4400, 2)];
  const every = kind === "grind" ? RATE / 130 : RATE / 260;
  let size = 1;
  const raw = new Float32Array(length + join);
  for (let i = 0; i < raw.length; i++) {
    if (i % Math.floor(every) === 0) size = 0.25 + Math.abs(grain()) ** 2;
    const n = white();
    let value = 0;
    for (const band of bands) value += band(n);
    raw[i] = value * size;
  }
  const buffer = context.createBuffer(1, length, RATE);
  const data = buffer.getChannelData(0);
  let loudest = 1e-9;
  for (let i = 0; i < length; i++) {
    const k = i < join ? i / join : 1;
    data[i] = raw[i]! * k + (i < join ? raw[length + i]! * (1 - k) : 0);
    loudest = Math.max(loudest, Math.abs(data[i]!));
  }
  for (let i = 0; i < length; i++) data[i] = (data[i]! / loudest) * 0.5;
  return buffer;
}

/** Keeps at most one running loop of each kind; `level` 0 ends it. Called every frame. */
export function createDrags(
  context: BaseAudioContext,
  output: AudioNode,
): (kind: Drag, level: number, rate: number) => void {
  const made: Partial<Record<Drag, AudioBuffer>> = {};
  const running: Partial<Record<Drag, { source: AudioBufferSourceNode; gain: GainNode }>> = {};
  return (kind, level, rate) => {
    let now = running[kind];
    if (level <= 0) {
      if (!now) return;
      now.gain.gain.setTargetAtTime(0, context.currentTime, 0.03);
      now.source.stop(context.currentTime + 0.15);
      delete running[kind];
      return;
    }
    if (!now) {
      const source = context.createBufferSource();
      const gain = context.createGain();
      source.buffer = made[kind] ??= loop(context, kind);
      source.loop = true;
      gain.gain.value = 0;
      source.connect(gain).connect(output);
      source.start();
      now = running[kind] = { source, gain };
    }
    now.gain.gain.setTargetAtTime(level, context.currentTime, 0.02);
    now.source.playbackRate.setTargetAtTime(rate, context.currentTime, 0.03);
  };
}
