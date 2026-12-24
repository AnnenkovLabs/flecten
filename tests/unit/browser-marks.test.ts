import { describe, expect, test } from "bun:test";
import type { BrowserMark } from "../../shared/browser";
import { describeMarks, underMark } from "../../src/browser/marks";
import { outlineLines } from "../../src/browser/outline";

const LINES = outlineLines(`- main [ref=e1] [box=0,0,800,600]:
  - heading "Price" [level=1] [ref=e2] [box=20,20,200,40]
  - paragraph [ref=e3] [box=20,80,400,20]: Ten euros
  - button "Buy" [ref=e4] [box=20,200,100,40]
  - iframe [ref=e5] [box=400,300,300,200]:
    - link "Terms" [ref=f1e2] [box=10,10,60,20]`);

const mark = (kind: BrowserMark["kind"], ...points: [number, number][]): BrowserMark => ({
  kind,
  colour: "red",
  points: points.map(([x, y]) => ({ x, y })),
});
const refs = (drawn: BrowserMark) => underMark(drawn, LINES).map((line) => line.ref);

describe("elements under the person's marks", () => {
  test("a box and a closed stroke take what lies mostly inside", () => {
    expect(refs(mark("box", [10, 10], [240, 110]))).toEqual(["e2"]);
    const ring: [number, number][] = [
      [10, 190],
      [70, 185],
      [135, 195],
      [140, 225],
      [120, 250],
      [60, 255],
      [10, 240],
      [8, 195],
    ];
    expect(refs(mark("pen", ...ring))).toEqual(["e4"]);
  });

  test("an arrow takes what its tip points at, a line what it crosses", () => {
    expect(refs(mark("arrow", [600, 100], [130, 215]))).toEqual(["e4"]);
    expect(refs(mark("pen", [50, 0], [50, 100]))).toEqual(["e2", "e3"]);
  });

  test("places what a frame holds by the frame's own corner", () => {
    expect(refs(mark("text", [420, 320]))).toEqual(["f1e2"]);
  });

  test("says each mark with its elements", () => {
    const drawn = [mark("box", [15, 195], [125, 245]), mark("arrow", [0, 0], [790, 590])];
    expect(describeMarks(drawn, LINES)).toBe(
      '1. red box around: button "Buy" [ref=e4]\n2. red arrow pointing at: no element of the page',
    );
  });
});
