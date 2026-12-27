import { expect, test } from "bun:test";
import { glideStep } from "../../ui/src/lib/thread-glide";

test("the view reaches the end without passing it, at any frame rate", () => {
  for (const frame of [4, 8, 16, 40]) {
    for (const target of [174, 26]) {
      let top = 100;
      let time = 0;
      while (top !== target) {
        const next = glideStep(top, target, frame);
        expect(Math.abs(target - next)).toBeLessThan(Math.abs(target - top));
        top = next;
        time += frame;
      }
      expect(time).toBeLessThan(450);
    }
  }
});
