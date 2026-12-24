// The recorded music of a round, on the audio clock: everything else in the round follows what is heard.
import type { Song } from "../games/songs";
import type { Track } from "../games/tracks";
import { createStore } from "./dsp";
import { latency } from "./latency";
import { createMaster } from "./mixer";
import { baseOf, VOICES, type Voice } from "./notes";

/** The limiter looks this far ahead, which delays everything: the music starts that much earlier. */
const LOOKAHEAD = 0.006;
/** Set going this long before it is due, so that the start itself is exact. */
const AHEAD = 0.25;
const LEVEL = 0.85;

export interface Music {
  /** Where effects go: the same limiter, but untouched by a stop. */
  effects: AudioNode;
  /** Fetches and decodes a track; `ready` once it is there, or has failed and the round goes without. */
  prepare(track: Track): void;
  readonly ready: boolean;
  /** The prepared track is the one that plays next. */
  load(song: Song): void;
  /** Every frame with the caller's song position; answers with the position that is heard. */
  update(position: number): number;
  /** The audio clock time at which `position` is heard; undefined while nothing plays. */
  clock(position: number): number | undefined;
  /** Something hit sings a note. */
  note(midi: number, delay: number, gain?: number): void;
  /** Goes over into the last hit of the track at `position`. */
  close(position: number): void;
  /** Stops the music and goes on from the same place. */
  hold(frozen: boolean): void;
  /** Deaf for a moment, while the music runs on. */
  hush(seconds: number): void;
  stop(): void;
}

export function createMusic(context: BaseAudioContext): Music {
  const master = createMaster(context);
  const effects = context.createGain();
  effects.connect(master);
  const band = context.createGain();
  band.gain.value = LEVEL;
  band.connect(master);
  const store = createStore();
  const voice = (name: Voice, midi: number) =>
    [`${name} ${baseOf(midi)}`, () => VOICES[name](context, baseOf(midi))] as const;
  store.prefill(
    Array.from({ length: 10 }, (_, i) => 60 + i * 4).flatMap((midi) => [
      voice("pluck", midi),
      voice("bell", midi + 12),
    ]),
  );

  let wanted: Track | undefined;
  let buffer: AudioBuffer | undefined;
  let ready = true;
  let song: Song | undefined;
  let playing: { source: AudioBufferSourceNode; level: GainNode } | undefined;
  /** Audio clock time of song position zero, as the limiter lets it out. */
  let origin: number | undefined;
  let frozen = false;

  const play = (when: number, offset: number): void => {
    const source = context.createBufferSource();
    source.buffer = buffer!;
    const level = context.createGain();
    // From the middle it comes in softly; from the beginning the first hit stays sharp.
    level.gain.setValueAtTime(offset > 0 ? 0 : 1, when);
    level.gain.linearRampToValueAtTime(1, when + 0.03);
    source.connect(level).connect(band);
    source.start(when, offset);
    source.onended = () => level.disconnect();
    playing = { source, level };
  };

  const silence = (seconds: number, when = context.currentTime): void => {
    if (!playing) return;
    const { source, level } = playing;
    playing = undefined;
    level.gain.cancelScheduledValues(when);
    level.gain.setTargetAtTime(0, when, seconds / 4);
    source.stop(when + seconds);
  };

  return {
    effects,
    get ready() {
      return ready;
    },
    prepare(track) {
      if (track === wanted) return;
      wanted = track;
      ready = false;
      buffer = undefined;
      void fetch(track.file)
        .then((file) => file.arrayBuffer())
        .then((bytes) => context.decodeAudioData(bytes))
        .then(
          (sound) => {
            if (track !== wanted) return;
            buffer = sound;
            ready = true;
          },
          () => {
            if (track !== wanted) return;
            // Asked for again next time.
            wanted = undefined;
            ready = true;
          },
        );
    },
    load(next) {
      silence(0.05);
      song = next;
      origin = undefined;
      frozen = false;
      band.gain.cancelScheduledValues(context.currentTime);
      band.gain.setValueAtTime(LEVEL, context.currentTime);
    },
    update(position) {
      if (!song || frozen) return position;
      const now = context.currentTime;
      // Fed early by what the headset adds, so that a beat is heard when it is seen.
      const late = LOOKAHEAD + latency(context);
      if (origin === undefined) {
        if (position < -AHEAD - late) return position;
        origin = now - position - late;
        // Started from the middle it is entered where it will be once it is heard.
        const when = Math.max(now, origin);
        if (buffer) play(when, when - origin);
      }
      return now - origin - late;
    },
    clock: (position) => (origin === undefined || frozen ? undefined : origin + position),
    note(midi, delay, gain = 0.5) {
      const when = context.currentTime + Math.max(0, delay - latency(context));
      for (const [name, pitch, size] of [
        ["pluck", midi, 0.45],
        ["bell", midi + 12, 0.16],
      ] as const) {
        const source = context.createBufferSource();
        const level = context.createGain();
        source.buffer = store.get(...voice(name, pitch));
        source.playbackRate.value = 2 ** ((pitch - baseOf(pitch)) / 12);
        level.gain.value = gain * size;
        source.connect(level).connect(effects);
        source.start(when);
        source.onended = () => level.disconnect();
      }
    },
    close(position) {
      if (!song || origin === undefined || !buffer || position >= song.last) return;
      const when = Math.max(context.currentTime, origin + position);
      silence(0.04, when);
      play(when, song.last);
    },
    hold(next) {
      if (next === frozen) return;
      frozen = next;
      if (!next) return;
      silence(0.25);
      origin = undefined;
    },
    hush(seconds) {
      const now = context.currentTime;
      band.gain.setTargetAtTime(LEVEL * 0.04, now, 0.03);
      band.gain.setTargetAtTime(LEVEL, now + seconds, 0.12);
    },
    stop() {
      silence(0.5);
      song = undefined;
      origin = undefined;
    },
  };
}
