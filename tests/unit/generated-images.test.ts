import { expect, test } from "bun:test";
import {
  failureMessage,
  frameCount,
  frameRatio,
  parsePictures,
  pictureFrames,
  picturePhase,
  progressParts,
} from "../../ui/src/lib/run/generated-images";

const result = parsePictures({
  kind: "generated_images",
  model: "sunburst",
  images: [{ path: "a.png", mediaType: "image/png", bytes: 3, width: 16, height: 9 }, null, {}],
});

test("result data is read defensively", () => {
  expect(result?.model).toBe("sunburst");
  expect(result?.pictures).toEqual([
    { path: "a.png", mediaType: "image/png", bytes: 3, width: 16, height: 9 },
  ]);
  expect(parsePictures({ kind: "image_error", message: "no" })).toBeUndefined();
  expect(failureMessage({ kind: "image_error", message: "Refused" }, "x")).toBe("Refused");
  expect(failureMessage(undefined, "Broken\n\nDo not retry.")).toBe("Broken");
});

test("frames follow the request while running and the pictures afterwards", () => {
  expect(frameRatio("16:9")).toBe(16 / 9);
  expect(frameRatio(undefined)).toBe(1);
  expect(frameRatio("7:0")).toBe(1);
  expect([frameCount(undefined), frameCount(3), frameCount(9)]).toEqual([1, 3, 4]);
  expect(picturePhase({ state: "queued", running: true })).toBe("pending");
  expect(picturePhase({ state: "cancelled" })).toBe("cancelled");
  expect(pictureFrames("pending", 3, undefined)).toHaveLength(3);
  expect(pictureFrames("done", 3, result)).toHaveLength(1);
  expect(pictureFrames("failed", 3, result)).toHaveLength(0);
});

test("the status line shows only what is known", () => {
  expect(progressParts(undefined, 1_000)).toEqual({ stage: "drawing" });
  expect(progressParts([{ index: 0, stage: "queued" }], 1_000)).toEqual({ stage: "queued" });
  expect(progressParts([undefined, { index: 1, stage: "drawing", progress: 0.5 }], 4_000)).toEqual({
    stage: "drawing",
    progress: 0.5,
    elapsedMs: 4_000,
  });
});
