import { expect, test } from "bun:test";
import { Vector3 } from "three";
import { createSong } from "../songs";
import { TRACKS } from "../tracks";
import type { Place } from "../types";
import { HILT, heightOf, SHOULDER, topOf } from "./field";
import { girth, KINDS } from "./kinds";
import { compose, type Throw } from "./waves";

const person = (eye: number, reach: number, seated = false): Place => ({
  spot: new Vector3(),
  head: { x: 0, z: 0 },
  eye,
  reach,
  room: 1.1,
  seated,
});
const PEOPLE = [person(1.62, 0.624), person(1.95, 0.74), person(1.2, 0.62, true)];

const rounds = TRACKS.map((track, round) => {
  const song = createSong(track);
  const until = song.last - 20.5 * song.beat;
  return { until, throws: compose(song.sections, song.beat, round, until) };
});

test("an arm three quarters to fully stretched meets every top on the outer part of the blade", () => {
  const top = new Vector3();
  const shoulder = new Vector3();
  for (const place of PEOPLE)
    for (const what of rounds.flatMap((round) => round.throws)) {
      shoulder.set((what.hand * 2 - 1) * SHOULDER.side, place.eye - SHOULDER.below, 0);
      const far = topOf(what, place, top).distanceTo(shoulder);
      expect(top.y).toBeCloseTo(heightOf(what, place));
      expect(far - HILT - place.reach).toBeGreaterThan(0.55);
      expect(far - HILT - place.reach * 0.75).toBeLessThan(0.84);
    }
});

test("every top is in view, and singles in a row swap side and height", () => {
  for (const { throws } of rounds) {
    for (const t of throws) expect(Math.abs(t.bearing)).toBeLessThanOrEqual(42);
    const alone = throws.map((t) => !t.fan && throws.filter((o) => o.at === t.at).length === 1);
    for (let i = 1; i < throws.length; i++) {
      if (!alone[i] || !alone[i - 1]) continue;
      expect(Math.sign(throws[i]!.bearing)).not.toBe(Math.sign(throws[i - 1]!.bearing));
      expect(throws[i]!.height > 0.5).not.toBe(throws[i - 1]!.height > 0.5);
    }
  }
});

test("they come up along a wide front, not where they top out", () => {
  for (const { throws } of rounds) {
    const from = throws.map((t) => t.from);
    expect(Math.max(...from) - Math.min(...from)).toBeGreaterThan(80);
    for (const t of throws) {
      expect(Math.abs(t.from)).toBeLessThanOrEqual(53);
      if (!t.fan) expect(Math.abs(t.from - t.bearing)).toBeGreaterThan(13);
    }
  }
});

test("few and slow to read: the pace climbs by thirds and no window is crowded", () => {
  for (const { throws, until } of rounds) {
    const pace = [0, 1, 2].map(
      (third) =>
        throws.filter((t) => Math.min(2, Math.floor((3 * t.at) / until)) === third).length /
        (until / 3),
    );
    for (const [third, rate] of [1.2, 1.8, 2.6].entries()) {
      expect(pace[third]).toBeGreaterThan(rate * 0.55);
      expect(pace[third]).toBeLessThan(rate * 1.15);
    }
    for (const t of throws) {
      const third = Math.min(2, Math.floor((3 * t.at) / until));
      const window = throws.filter((o) => o.at <= t.at && o.at > t.at - 3);
      expect(window.length).toBeLessThanOrEqual([6, 8, 11][third]!);
    }
  }
});

test("a fan is one long stroke of separate fruit, and other groups stay clear of each other", () => {
  const place = PEOPLE[0]!;
  const tops = (group: Throw[]) => group.map((t) => topOf(t, place, new Vector3()));
  for (const { throws } of rounds) {
    const fans = new Set(throws.map((t) => t.fan).filter(Boolean));
    for (const fan of fans) {
      const group = throws.filter((t) => t.fan === fan);
      const at = tops(group);
      expect(group.length).toBeLessThanOrEqual(4);
      expect(at[0]!.distanceTo(at.at(-1)!)).toBeGreaterThan(0.9);
      for (let i = 1; i < group.length; i++) {
        const sizes = girth(KINDS[group[i]!.kind]!) + girth(KINDS[group[i - 1]!.kind]!);
        expect(at[i]!.distanceTo(at[i - 1]!)).toBeGreaterThan(sizes);
      }
    }
    for (const [i, one] of throws.entries())
      for (const other of throws.slice(i + 1)) {
        if (Math.abs(other.at - one.at) > 0.6 || Math.abs(other.at - one.at) < 0.05) continue;
        const [a, b] = tops([one, other]);
        expect(a!.distanceTo(b!)).toBeGreaterThan(0.25);
      }
  }
});
