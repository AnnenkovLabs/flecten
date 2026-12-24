import { expect, test } from "bun:test";
import { createTurns, FRAME } from "./turns";

const frame = (level: number) => new Float32Array(FRAME).fill(level);

test("a sentence starts, is confirmed after 200 ms and ends after 600 ms of quiet with its pre-roll", () => {
  const seen: string[] = [];
  let samples = 0;
  const turns = createTurns((turn) => {
    seen.push(turn.type);
    if (turn.type === "ended") samples = turn.audio.length;
  });
  for (let i = 0; i < 20; i++) turns.push(frame(0.001), 0.01, false);
  for (let i = 0; i < 10; i++) turns.push(frame(0.1), 0.9, false);
  for (let i = 0; i < 19; i++) turns.push(frame(0.001), 0.01, false);
  expect(seen).toEqual(["started", "confirmed", "ended"]);
  expect(samples).toBe((9 + 10 + 19) * FRAME);
});

test("the teammate's own echo does not count as the person", () => {
  const seen: string[] = [];
  const turns = createTurns((turn) => seen.push(turn.type));
  for (let i = 0; i < 100; i++) turns.push(frame(0.015), 0.9, true);
  expect(seen).toEqual([]);
  for (let i = 0; i < 8; i++) turns.push(frame(0.2), 0.9, true);
  expect(seen).toEqual(["started", "confirmed"]);
});
