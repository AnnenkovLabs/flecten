import { afterAll, describe, expect, test } from "bun:test";
import { THEME_IDS } from "../../shared/theme";
import { changeTheme, frontGeometry, THEME_ARRIVALS } from "../../ui/src/lib/themes/transition";

describe("theme arrival", () => {
  test("the final front covers every corner from any origin", () => {
    const [width, height] = [1480, 940];
    const corners = [
      [0, 0],
      [width, 0],
      [0, height],
      [width, height],
    ] as const;
    for (const theme of THEME_IDS) {
      const { front, soft } = THEME_ARRIVALS[theme];
      for (const [x, y] of [...corners, [700, 200] as const]) {
        const { at, end } = frontGeometry(theme, x, y, width, height);
        for (const [cx, cy] of corners) {
          // Bloom: solid up to 68% of an ellipse 1.35 wide. Band: solid up to `soft` behind the front.
          if (front === "bloom") {
            expect(Math.hypot((cx - x) / 1.35, cy - y)).toBeLessThanOrEqual(end * 0.68);
          } else {
            const corner = frontGeometry(theme, cx, cy, width, height).at;
            expect(Math.abs(corner - at)).toBeLessThanOrEqual(end - soft + 1);
          }
        }
      }
    }
  });
});

describe("theme change under a picture", () => {
  const saved = { document: globalThis.document, window: globalThis.window };
  afterAll(() => Object.assign(globalThis, saved));

  test("changes join the pending picture, and a later one waits only for a hurried front", async () => {
    const applied: string[] = [];
    const rates: number[] = [];
    const transitions: Array<{ take(): void; finish(): Promise<void> }> = [];
    const root = {
      dataset: {} as Record<string, string>,
      style: { setProperty() {}, removeProperty() {} },
      animate: () => ({
        currentTime: 0,
        effect: { getComputedTiming: () => ({ duration: 220 }) },
        updatePlaybackRate: (rate: number) => rates.push(rate),
        cancel() {},
      }),
    };
    Object.assign(globalThis, {
      window: {
        addEventListener() {},
        removeEventListener() {},
        matchMedia: () => ({ matches: false }),
      },
      document: {
        documentElement: root,
        visibilityState: "visible",
        startViewTransition(update: () => void) {
          const ready = Promise.withResolvers<void>();
          const finished = Promise.withResolvers<void>();
          transitions.push({
            take() {
              update();
              ready.resolve();
            },
            async finish() {
              finished.resolve();
              await finished.promise;
              await Promise.resolve();
            },
          });
          return { ready: ready.promise, finished: finished.promise };
        },
      },
    });

    changeTheme(() => applied.push("a"), {});
    changeTheme(() => applied.push("b"), {});
    expect([transitions.length, applied.length]).toEqual([1, 0]);
    transitions[0]?.take();
    await Promise.resolve();
    expect(applied).toEqual(["a", "b"]);

    changeTheme(() => applied.push("live"));
    changeTheme(() => applied.push("c"), {});
    expect(applied).toEqual(["a", "b", "live"]);
    expect(rates).toEqual([220 / 90]);
    expect(transitions.length).toBe(1);

    await transitions[0]?.finish();
    expect(transitions.length).toBe(2);
    transitions[1]?.take();
    expect(applied).toEqual(["a", "b", "live", "c"]);
    await transitions[1]?.finish();
    expect(root.dataset).toEqual({});
  });
});
