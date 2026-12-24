import { expect, test } from "bun:test";
import { createSquatWatch } from "./squat-watch";

const DT = 1 / 72;

function squat(watch: ReturnType<typeof createSquatWatch>, standing: number, drop: number) {
  let done: number | undefined;
  for (let i = 0; i < 144; i++)
    done = watch.update(standing - drop * Math.sin((i / 144) * Math.PI) ** 2, DT) ?? done;
  return done;
}

test("counts squats, not nods, and starts over in another library", () => {
  const watch = createSquatWatch();
  for (let i = 1; i <= 10; i++) expect(squat(watch, 1.62, 0.42)).toBe(i);
  expect(squat(watch, 1.62, 0.12)).toBeUndefined();
  watch.reset();
  expect(squat(watch, 1.62, 0.42)).toBe(1);
});

test("a person who came in seated stands up and is measured anew", () => {
  const watch = createSquatWatch();
  for (let i = 0; i < 72; i++) expect(watch.update(1.2, DT)).toBeUndefined();
  for (let i = 0; i < 72; i++) expect(watch.update(1.2 + (0.42 * i) / 72, DT)).toBeUndefined();
  for (let i = 0; i < 72; i++) expect(watch.update(1.62, DT)).toBeUndefined();
  expect(squat(watch, 1.62, 0.42)).toBe(1);
});
