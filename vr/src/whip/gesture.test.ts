import { expect, test } from "bun:test";
import { Vector3 } from "three";
import { createGesture } from "./gesture";

const head = new Vector3(0, 1.2, 0);

/** A hand going round `turns` times, one turn a second, `aside` metres beside the head. */
function swing(turns: number, aside = 0): number {
  const gesture = createGesture();
  const hand = new Vector3();
  let earned = 0;
  for (let time = 0; time <= turns; time += 1 / 72) {
    hand.set(
      head.x + aside + Math.cos(time * Math.PI * 2) * 0.22,
      head.y + 0.25,
      head.z + Math.sin(time * Math.PI * 2) * 0.22,
    );
    if (gesture.update(time, head, hand)) earned++;
  }
  return earned;
}

test("three circles above the head earn it, two do not, and circles beside the head do not", () => {
  expect(swing(3.05)).toBe(1);
  expect(swing(2)).toBe(0);
  expect(swing(8, 0.5)).toBe(0);
});
