import { expect, test } from "bun:test";
import { createWrist } from "./wrist";

/** Four seconds at 72 Hz: the grip swings `reach` metres and `angle` radians, twice a second. */
function swing(reach: number, angle: number) {
  const wrist = createWrist();
  for (let i = 0; i <= 288; i++) {
    const t = i / 72;
    const s = Math.sin(t * Math.PI * 2);
    wrist.push(
      t,
      0.2,
      1 + s * reach,
      -0.3,
      Math.sin((s * angle) / 2),
      0,
      0,
      Math.cos((s * angle) / 2),
    );
  }
  return wrist;
}

test("flicking from the wrist widens gradually, arm swings and resting do not", () => {
  expect(swing(0.02, 0.9).widen).toBeGreaterThan(0.3);
  expect(swing(0.35, 0.9).widen).toBe(0);
  expect(swing(0.0003, 0).widen).toBe(0);
  expect(swing(0.35, 0.9).travel(3)).toBeGreaterThan(0.5);
});
