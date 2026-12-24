// The music of one good round with its cuts, rendered offline, as a stereo WAV in base64.
import { createEffects } from "../../sound/effects";
import { createMusic } from "../../sound/music";
import { chart, type Level } from "../chart";
import { createSong } from "../songs";
import { TRACKS } from "../tracks";

const RATE = 44100;
const STEP = 0.5;

export async function renderSong(index: number, seconds = 60, level: Level = 1): Promise<string> {
  const song = createSong(TRACKS[index]!);
  const context = new OfflineAudioContext(2, Math.ceil(seconds * RATE), RATE);
  const music = createMusic(context);
  const effects = createEffects(context, music.effects);
  music.prepare(song.track);
  while (!music.ready) await new Promise((next) => setTimeout(next, 20));
  music.load(song);
  const cuts = chart(song, 0, level).notes;
  let next = 0;
  // Fed a little at a time, as in the headset: thousands of waiting nodes would slow the render to a crawl.
  const feed = (now: number): void => {
    music.update(now);
    for (; next < cuts.length && cuts[next]!.at < now + STEP; next++) {
      const note = cuts[next]!;
      const when = music.clock(note.at);
      if (when !== undefined) effects.cue(when, note.hand ? 1.06 : 0.94).level(0.9);
    }
  };
  for (let now = STEP; now < seconds; now += STEP)
    void context.suspend(now).then(() => {
      feed(context.currentTime);
      void context.resume();
    });
  feed(0);
  const rendered = await context.startRendering();
  const ears = [rendered.getChannelData(0), rendered.getChannelData(1)] as const;
  const bytes = new Uint8Array(44 + rendered.length * 4);
  const view = new DataView(bytes.buffer);
  const text = (offset: number, value: string): void => {
    for (let i = 0; i < value.length; i++) bytes[offset + i] = value.charCodeAt(i);
  };
  text(0, "RIFF");
  view.setUint32(4, 36 + rendered.length * 4, true);
  text(8, "WAVEfmt ");
  view.setUint32(16, 16, true);
  view.setUint16(20, 1, true);
  view.setUint16(22, 2, true);
  view.setUint32(24, RATE, true);
  view.setUint32(28, RATE * 4, true);
  view.setUint16(32, 4, true);
  view.setUint16(34, 16, true);
  text(36, "data");
  view.setUint32(40, rendered.length * 4, true);
  for (let i = 0; i < rendered.length; i++)
    for (let ear = 0; ear < 2; ear++)
      view.setInt16(44 + i * 4 + ear * 2, Math.max(-1, Math.min(1, ears[ear]![i]!)) * 32767, true);
  let binary = "";
  for (let i = 0; i < bytes.length; i += 32768)
    binary += String.fromCharCode(...bytes.subarray(i, i + 32768));
  return btoa(binary);
}
