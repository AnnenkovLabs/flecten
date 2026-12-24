import { type Quaternion, Vector3 } from "three";
import {
  CAT,
  CLOCK,
  FIRE,
  FIREPLACE,
  GLOBE,
  LAPTOP,
  onFarWall,
  TABLE,
  TREE,
  WINDOW,
} from "../room/layout";

/**
 * The room's sound, made with WebAudio: fire, muffled wind, room tone, the clock and typing.
 * The host calls `ambience.start(context)` inside a user gesture; the room does the rest.
 */
export interface Ambience {
  start(context: AudioContext): void;
  /** One volume for all of it, 0 to 1. */
  volume(value: number): void;
  /** Once a frame: where the head is, how hard the fire burns and how the wind blows (0 to 1). */
  update(head: { position: Vector3; quaternion: Quaternion }, fire: number, wind: number): void;
  key(): void;
  crack(strength?: number): void;
  /** The cat: a purr under the hand, a soft pat of paws. */
  purr(): void;
  paw(): void;
  /** The snow globe. */
  chime(): void;
  /** The hidden things: a golden ball, a cuckoo, something alive in a stocking. */
  ring(): void;
  cuckoo(): void;
  rustle(): void;
}

type Point = readonly [number, number, number];

function noise(context: AudioContext, seconds: number, brown: boolean): AudioBuffer {
  const buffer = context.createBuffer(
    1,
    Math.floor(context.sampleRate * seconds),
    context.sampleRate,
  );
  const data = buffer.getChannelData(0);
  let last = 0;
  for (let i = 0; i < data.length; i++) {
    const white = Math.random() * 2 - 1;
    last = (last + white * 0.02) / 1.02;
    data[i] = brown ? last * 3.5 : white;
  }
  // Crossfade the ends so the loop has no click.
  const fade = Math.floor(context.sampleRate * 0.25);
  for (let i = 0; i < fade; i++) {
    const k = i / fade;
    data[i] = data[i]! * k + data[data.length - fade + i]! * (1 - k);
  }
  return buffer;
}

export function createAmbience(): Ambience {
  let context: AudioContext | undefined;
  let master: GainNode;
  let white: AudioBuffer;
  let fireBed: GainNode;
  let fireAt: PannerNode;
  let keysAt: PannerNode;
  let clockAt: PannerNode;
  let catAt: PannerNode;
  let globeAt: PannerNode;
  let treeAt: PannerNode;
  let stockingAt: PannerNode;
  let gusts: GainNode;
  let gustLevel = 0;
  let level = 0.55;
  let nextCrackle = 0;
  let nextTick = 0;
  let fireLevel = 1;
  const forward = new Vector3();
  const up = new Vector3();

  const panner = (at: Point, reference: number): PannerNode => {
    const node = context!.createPanner();
    node.panningModel = "HRTF";
    node.distanceModel = "inverse";
    node.refDistance = reference;
    node.positionX.value = at[0];
    node.positionY.value = at[1];
    node.positionZ.value = at[2];
    node.connect(master);
    return node;
  };
  const filtered = (type: BiquadFilterType, frequency: number, q = 0.7): BiquadFilterNode => {
    const filter = context!.createBiquadFilter();
    filter.type = type;
    filter.frequency.value = frequency;
    filter.Q.value = q;
    return filter;
  };
  const gain = (value: number, to: AudioNode): GainNode => {
    const node = context!.createGain();
    node.gain.value = value;
    node.connect(to);
    return node;
  };
  const loop = (buffer: AudioBuffer, through: AudioNode): void => {
    const source = context!.createBufferSource();
    source.buffer = buffer;
    source.loop = true;
    source.connect(through);
    source.start();
  };
  /** One struck note that dies away. */
  const note = (
    to: AudioNode,
    when: number,
    frequency: number,
    peak: number,
    length: number,
  ): void => {
    const bell = context!.createOscillator();
    bell.frequency.value = frequency;
    const envelope = gain(0, to);
    envelope.gain.setValueAtTime(0, when);
    envelope.gain.linearRampToValueAtTime(peak, when + 0.008);
    envelope.gain.exponentialRampToValueAtTime(0.0005, when + length);
    bell.connect(envelope);
    bell.start(when);
    bell.stop(when + length + 0.1);
  };
  /** A short shaped grain of noise: crackles, ticks and key strokes are all this. */
  const click = (
    to: AudioNode,
    when: number,
    frequency: number,
    q: number,
    peak: number,
    length: number,
  ): void => {
    const source = context!.createBufferSource();
    source.buffer = white;
    const filter = filtered("bandpass", frequency, q);
    const envelope = gain(0, to);
    envelope.gain.setValueAtTime(0, when);
    envelope.gain.linearRampToValueAtTime(peak, when + 0.0015);
    envelope.gain.exponentialRampToValueAtTime(0.0005, when + length);
    source.connect(filter).connect(envelope);
    source.start(when, Math.random() * 0.8, length + 0.02);
  };

  return {
    start(next) {
      if (context) return void context.resume();
      context = next;
      master = gain(level, context.destination);
      white = noise(context, 1.2, false);
      const brown = noise(context, 7, true);

      fireAt = panner([FIRE.x, FIRE.y, FIRE.z], 0.8);
      fireBed = gain(0.2, fireAt);
      const low = filtered("lowpass", 320);
      low.connect(fireBed);
      loop(brown, low);

      // Wind muffled by the glass, its pitch wandering on two slow cycles.
      const [wx, wz] = onFarWall((WINDOW.u0 + WINDOW.u1) / 2, 0.1);
      const windAt = panner([wx, (WINDOW.y0 + WINDOW.y1) / 2, wz], 1.2);
      const windGain = gain(0.1, windAt);
      gusts = gain(0, windAt);
      const whistle = filtered("bandpass", 520, 3.5);
      whistle.connect(gusts);
      loop(noise(context, 9, true), whistle);
      const band = filtered("bandpass", 260, 1.6);
      band.connect(windGain);
      loop(noise(context, 11, true), band);
      for (const [rate, depth, target] of [
        [0.07, 90, band.frequency],
        [0.11, 0.05, windGain.gain],
      ] as const) {
        const wave = context.createOscillator();
        wave.frequency.value = rate;
        const amount = context.createGain();
        amount.gain.value = depth;
        wave.connect(amount).connect(target);
        wave.start();
      }

      const room = filtered("lowpass", 110);
      room.connect(gain(0.06, master));
      loop(brown, room);

      catAt = panner([CAT.x, CAT.seat + 0.1, CAT.z], 0.5);
      globeAt = panner([GLOBE.x, TABLE.y + 0.1, GLOBE.z], 0.5);
      treeAt = panner([TREE.x, 1.1, TREE.z], 1);
      const [sx, sz] = onFarWall(FIREPLACE.u, FIREPLACE.depth + 0.23);
      stockingAt = panner([sx, FIREPLACE.mantel - 0.2, sz], 0.8);
      const [cx, cz] = onFarWall(CLOCK.u, FIREPLACE.depth + 0.05);
      clockAt = panner([cx, CLOCK.y, cz], 0.7);
      keysAt = panner([LAPTOP.x, TABLE.y + 0.02, LAPTOP.z], 0.6);
    },
    volume(value) {
      level = value;
      if (context) master.gain.setTargetAtTime(value, context.currentTime, 0.08);
    },
    update(head, fire, wind) {
      if (!context || context.state !== "running") return;
      const listener = context.listener;
      forward.set(0, 0, -1).applyQuaternion(head.quaternion);
      up.set(0, 1, 0).applyQuaternion(head.quaternion);
      if (listener.positionX) {
        listener.positionX.value = head.position.x;
        listener.positionY.value = head.position.y;
        listener.positionZ.value = head.position.z;
        listener.forwardX.value = forward.x;
        listener.forwardY.value = forward.y;
        listener.forwardZ.value = forward.z;
        listener.upX.value = up.x;
        listener.upY.value = up.y;
        listener.upZ.value = up.z;
      }
      const now = context.currentTime;
      // The roar and the crackle rise and fall with the flame that is on screen.
      if (Math.abs(fire - fireLevel) > 0.035) {
        fireLevel = fire;
        fireBed.gain.setTargetAtTime(0.2 * fire * fire * fire, now, 0.07);
      }
      if (Math.abs(wind - gustLevel) > 0.08) {
        gustLevel = wind;
        gusts.gain.setTargetAtTime(0.09 * wind, now, 0.6);
      }
      if (now >= nextCrackle) {
        const big = Math.random() > 0.9;
        click(
          fireAt,
          now + 0.02,
          900 + Math.random() * 2600,
          2.5,
          (big ? 0.34 : 0.1) * fire,
          big ? 0.05 : 0.014,
        );
        nextCrackle = now + (Math.random() ** 2 * 0.55 + 0.03) / Math.max(0.6, fire);
      }
      if (now >= nextTick - 0.1) {
        const when = Math.max(now, nextTick);
        const even = Math.round(when) % 2 === 0;
        click(clockAt, when, even ? 2300 : 1900, 9, 0.11, 0.02);
        nextTick = when + 1;
      }
    },
    key() {
      if (!context || context.state !== "running") return;
      click(
        keysAt,
        context.currentTime,
        1500 + Math.random() * 1400,
        1.8,
        0.09 + Math.random() * 0.06,
        0.022,
      );
    },
    crack(strength = 1) {
      if (!context || context.state !== "running") return;
      const now = context.currentTime;
      click(fireAt, now, 1800, 1, 1.1 * strength, 0.07);
      click(fireAt, now + 0.035, 650, 1.4, 0.8 * strength, 0.16);
      click(fireAt, now + 0.11, 3200, 3, 0.35 * strength, 0.04);
    },
    purr() {
      if (!context || context.state !== "running") return;
      const now = context.currentTime;
      for (let i = 0; i < 22; i++)
        click(
          catAt,
          now + i * 0.04,
          90 + (i % 3) * 12,
          2,
          0.5 * Math.sin((i / 22) * Math.PI),
          0.034,
        );
    },
    paw() {
      if (!context || context.state !== "running") return;
      const now = context.currentTime;
      for (const at of [0, 0.22]) click(catAt, now + at, 260, 0.9, 0.3, 0.07);
    },
    chime() {
      if (!context || context.state !== "running") return;
      const now = context.currentTime;
      [1568, 2093, 2637, 3136].forEach((frequency, i) => {
        note(globeAt, now + i * 0.075, frequency, 0.09, 0.9);
      });
    },
    ring() {
      if (!context || context.state !== "running") return;
      const now = context.currentTime;
      for (const [frequency, peak] of [
        [1318, 0.22],
        [2637, 0.1],
        [3322, 0.07],
        [5274, 0.03],
      ] as const)
        note(treeAt, now, frequency, peak, 1.8);
    },
    cuckoo() {
      if (!context || context.state !== "running") return;
      const now = context.currentTime;
      for (const at of [0.45, 1.65]) {
        note(clockAt, now + at, 740, 0.3, 0.3);
        note(clockAt, now + at + 0.28, 587, 0.28, 0.45);
      }
    },
    rustle() {
      if (!context || context.state !== "running") return;
      const now = context.currentTime;
      for (let i = 0; i < 9; i++)
        click(
          stockingAt,
          now + i * 0.06 + Math.random() * 0.03,
          1800 + Math.random() * 2400,
          0.8,
          0.22,
          0.05,
        );
      // And one squeak from inside.
      note(stockingAt, now + 0.34, 2350, 0.07, 0.12);
    },
  };
}

export const ambience: Ambience = createAmbience();
