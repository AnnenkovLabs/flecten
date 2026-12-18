import { describe, expect, test } from "bun:test";
import {
  clampPan,
  fitLayout,
  isInsideImage,
  minimapViewport,
  panFromMinimapPoint,
  stagePointToNormalizedImage,
  zoomAtPoint,
} from "../../ui/src/lib/image-viewer/geometry";

describe("image-viewer geometry", () => {
  const stage = { left: 0, top: 50, width: 1000, height: 700 };

  test("fitLayout scales large images inside stage and preserves small images at 1:1", () => {
    const big = fitLayout(2000, 1000, 1000, 700, 0, 50);
    expect(big.baseWidth).toBeCloseTo(900, 5);
    expect(big.baseHeight).toBeCloseTo(450, 5);
    expect(big.fitScale).toBeCloseTo(0.45, 5);
    expect(big.actualZoom).toBeCloseTo(1 / 0.45, 5);

    const small = fitLayout(200, 120, 1000, 700, 0, 50);
    expect(small.fitScale).toBe(1);
    expect(small.baseWidth).toBe(200);
    expect(small.baseHeight).toBe(120);
  });

  test("zoomAtPoint keeps the exact hovered image coordinate stationary", () => {
    const layout = fitLayout(1600, 900, stage.width, stage.height, 0, 48);
    const cursorX = 720;
    const cursorY = 310;
    const before = stagePointToNormalizedImage(
      cursorX,
      cursorY,
      stage,
      layout,
      1,
      { x: 0, y: 0 },
      0,
      false,
      false,
    );
    const zoomed = zoomAtPoint(1, { x: 0, y: 0 }, 3.5, cursorX, cursorY, stage);
    const after = stagePointToNormalizedImage(
      cursorX,
      cursorY,
      stage,
      layout,
      zoomed.zoom,
      zoomed.pan,
      0,
      false,
      false,
    );
    expect(before).not.toBeNull();
    expect(after).not.toBeNull();
    if (!before || !after) throw new Error("Expected image coordinates");
    expect(after.x).toBeCloseTo(before.x, 6);
    expect(after.y).toBeCloseTo(before.y, 6);
  });

  test("stagePointToNormalizedImage accurately inverts 90/180/270 rotations and flips", () => {
    const layout90 = fitLayout(400, 200, stage.width, stage.height, 90, 48);
    // At 90deg clockwise, top-right of visual box corresponds to original top-left (0, 0) -> wait:
    // Center offset (ix = -200, iy = -100) rotated 90deg CW -> (rx = 100, ry = -200).
    const centerX = stage.left + stage.width / 2;
    const centerY = stage.top + stage.height / 2;
    const topRight = stagePointToNormalizedImage(
      centerX + layout90.baseHeight / 2,
      centerY - layout90.baseWidth / 2,
      stage,
      layout90,
      1,
      { x: 0, y: 0 },
      90,
      false,
      false,
    );
    expect(topRight?.x).toBeCloseTo(0, 6);
    expect(topRight?.y).toBeCloseTo(0, 6);
    expect(isInsideImage(topRight)).toBe(true);

    const flipped = stagePointToNormalizedImage(
      centerX + 50,
      centerY,
      stage,
      fitLayout(400, 200, stage.width, stage.height, 0, 48),
      1,
      { x: 0, y: 0 },
      0,
      true,
      false,
    );
    expect(flipped?.x).toBeCloseTo(0.375, 6);
    expect(flipped?.y).toBeCloseTo(0.5, 6);
  });

  test("clampPan allows free dragging for zoomed small images and centers at Fit", () => {
    expect(clampPan({ x: 120, y: -80 }, 320, 200, 1, 1480, 820)).toEqual({ x: 0, y: 0 });
    expect(clampPan({ x: 120, y: -80 }, 320, 200, 2, 1480, 820)).toEqual({ x: 120, y: -80 });
  });

  test("minimapViewport reports overflow and round-trips pan coordinates", () => {
    const fit = minimapViewport(800, 500, 1, { x: 0, y: 0 }, 1000, 700);
    expect(fit.overflows).toBe(false);

    const pan = clampPan({ x: -240, y: 120 }, 800, 500, 3, 1000, 700);
    const view = minimapViewport(800, 500, 3, pan, 1000, 700);
    expect(view.overflows).toBe(true);
    expect(view.w).toBeCloseTo(1000 / 2400, 5);
    expect(view.h).toBeCloseTo(700 / 1500, 5);

    const roundTrip = panFromMinimapPoint(
      view.x + view.w / 2,
      view.y + view.h / 2,
      800,
      500,
      3,
      1000,
      700,
    );
    expect(roundTrip.x).toBeCloseTo(pan.x, 4);
    expect(roundTrip.y).toBeCloseTo(pan.y, 4);
  });
});
