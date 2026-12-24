import { describe, expect, test } from "bun:test";
import type { BrowserMark } from "../../shared/browser";
import {
  COLOURS,
  drawKey,
  extendMark,
  hasDrawing,
  keepsMark,
  markLines,
  paintMarks,
  startMark,
} from "../../ui/src/lib/browser/draw";

const mark = (kind: BrowserMark["kind"], ...points: [number, number][]): BrowserMark => ({
  kind,
  colour: "blue",
  points: points.map(([x, y]) => ({ x, y })),
});

/** Writes down what is asked of the canvas. */
function recorder() {
  const calls: string[] = [];
  const pen = new Proxy({} as Record<string, unknown>, {
    get:
      (_, name: string) =>
      (...args: unknown[]) =>
        calls.push(`${name} ${args.join(" ")}`.trim()),
    set: (_, name: string, value) => {
      calls.push(`${name}=${value}`);
      return true;
    },
  });
  return { calls, pen: pen as unknown as Parameters<typeof paintMarks>[0] };
}

describe("drawing on a paused page", () => {
  test("a pen collects the way, a shape keeps both ends", () => {
    let pen = startMark("pen", "red", { x: 0, y: 0 });
    pen = extendMark(pen, { x: 1, y: 0 });
    pen = extendMark(pen, { x: 5, y: 0 });
    pen = extendMark(pen, { x: 9, y: 0 });
    expect(pen.points.map((point) => point.x)).toEqual([0, 5, 9]);

    let box = startMark("box", "red", { x: 10, y: 10 });
    box = extendMark(box, { x: 30, y: 20 });
    box = extendMark(box, { x: 50, y: 40 });
    expect(box.points).toEqual([
      { x: 10, y: 10 },
      { x: 50, y: 40 },
    ]);
    expect(keepsMark(box)).toBeTrue();
    expect(keepsMark(startMark("box", "red", { x: 1, y: 1 }))).toBeFalse();
    expect(keepsMark(startMark("pen", "red", { x: 1, y: 1 }))).toBeTrue();
    expect(keepsMark({ ...mark("text", [1, 1]), text: "  " })).toBeFalse();
  });

  test("gives the lines of each mark", () => {
    expect(markLines(mark("box", [1, 2], [5, 8]))).toEqual([
      [
        { x: 1, y: 2 },
        { x: 5, y: 2 },
        { x: 5, y: 8 },
        { x: 1, y: 8 },
        { x: 1, y: 2 },
      ],
    ]);
    const [shaft, head] = markLines(mark("arrow", [0, 0], [100, 0]));
    expect(shaft).toEqual([
      { x: 0, y: 0 },
      { x: 100, y: 0 },
    ]);
    // The head closes at the tip and opens toward the tail.
    expect(head?.[0]).toEqual({ x: 100, y: 0 });
    expect(head?.[3]).toEqual({ x: 100, y: 0 });
    expect(head?.[1]?.x).toBeLessThan(100);
    expect(markLines(mark("pen", [3, 3]))[0]).toHaveLength(2);
  });

  test("paints a white edge under every line, at the picture's scale", () => {
    const { calls, pen } = recorder();
    paintMarks(pen, [mark("pen", [0, 0], [10, 10]), { ...mark("text", [4, 4]), text: "Hi" }], 2);
    expect(calls).toContain("scale 2 2");
    const styles = calls.filter((call) => call.startsWith("strokeStyle"));
    expect(styles).toEqual(["strokeStyle=#fff", `strokeStyle=${COLOURS.blue}`, "strokeStyle=#fff"]);
    expect(calls.filter((call) => call.startsWith("lineWidth"))).toEqual([
      "lineWidth=5",
      "lineWidth=3",
      "lineWidth=4",
    ]);
    expect(calls.indexOf("strokeText Hi 4 4")).toBeLessThan(calls.indexOf("fillText Hi 4 4"));
  });

  test("knows whether there is something to lose", () => {
    expect(hasDrawing({ marks: [], text: "  " })).toBeFalse();
    expect(hasDrawing({ marks: [], text: "bigger" })).toBeTrue();
    expect(hasDrawing({ marks: [mark("pen", [0, 0])], text: "" })).toBeTrue();
  });

  test("reads the shortcuts by the physical key", () => {
    const press = (key: string, code: string, ctrlKey = false, typing = false) =>
      drawKey({ key, code, ctrlKey, metaKey: false, altKey: false }, typing);
    expect(press("з", "KeyP")).toBe("pen");
    expect(press("a", "KeyA")).toBe("arrow");
    expect(press("b", "KeyB")).toBe("box");
    expect(press("t", "KeyT")).toBe("text");
    expect(press("z", "KeyZ", true)).toBe("undo");
    expect(press("Enter", "Enter", true, true)).toBe("continue");
    expect(press("Escape", "Escape", false, true)).toBe("escape");
    // In the text field letters are letters and Ctrl+Z is its own.
    expect(press("p", "KeyP", false, true)).toBeNull();
    expect(press("z", "KeyZ", true, true)).toBeNull();
  });
});
