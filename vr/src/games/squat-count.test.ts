import { expect, test } from "bun:test";
import { createSquatCounter, type SquatEvent } from "./squat-count";

/** Down by `drop` and up again over three seconds, with a centimetre of tracking noise. */
function squat(counter: ReturnType<typeof createSquatCounter>, drop: number): SquatEvent[] {
  const events: SquatEvent[] = [];
  for (let i = 0; i < 216; i++) {
    const bend = Math.sin((i / 216) * Math.PI) ** 2;
    const event = counter.step(1.62 - drop * bend + (i % 2 ? 0.01 : -0.01), 1 / 72);
    if (event) events.push(event);
  }
  return events;
}

test("counts only honest squats and survives noise", () => {
  const counter = createSquatCounter(1.62);
  expect(squat(counter, 0.45)).toEqual(["down", "rep"]);
  expect(squat(counter, 0.24)).toEqual(["shallow"]);
  expect(squat(counter, 0.05)).toEqual([]);
  expect(squat(counter, 0.38)).toEqual(["down", "rep"]);
  // A tracking glitch to the floor is ignored.
  expect(counter.step(0.4, 1 / 72)).toBeUndefined();
  expect([counter.count, counter.shallow]).toEqual([2, 1]);
  // Tracking that comes back with the head low is believed, and counting goes on.
  for (let i = 0; i < 72; i++) counter.step(1.2, 1 / 72);
  for (let i = 0; i < 72; i++) counter.step(1.62, 1 / 72);
  expect(squat(counter, 0.45)).toContain("rep");
});
