import { expect, test } from "bun:test";
import { createSketch } from "../../ui/src/lib/image-sketch/plan";

test("one seed always gives one drawing, and its attempts differ", () => {
  const first = createSketch("a cat in a window", 1.5);
  const again = createSketch("a cat in a window", 1.5);
  const passes = [first(), first(), first()];
  expect(passes).toEqual([again(), again(), again()]);
  expect(new Set(passes.map((pass) => JSON.stringify(pass.strokes))).size).toBe(3);
});

test("strokes are drawn one after another, in finite time", () => {
  for (let seed = 0; seed < 200; seed += 1) {
    const pass = createSketch(`seed ${seed}`, seed % 2 ? 16 / 9 : 2 / 3)();
    let free = 0;
    for (const stroke of pass.strokes) {
      expect(stroke.start).toBeGreaterThanOrEqual(free);
      free = stroke.start + stroke.duration;
      for (const point of stroke.points)
        expect(Number.isFinite(point.x + point.y + point.width + point.at)).toBe(true);
    }
    expect(pass.strokes.length).toBeGreaterThan(2);
    expect(pass.duration).toBeGreaterThan(free);
    expect(pass.duration).toBeLessThan(60_000);
  }
});
