import { expect, test } from "bun:test";
import manifest from "../../../public/town/village.json";
import { angleAt, angles, CELL, direction, type Manifest, pixelAt, stops } from "./projection";

test("pixels and angles map back and forth, rising and falling", () => {
  for (const table of [
    stops([
      [-55, -10, 12],
      [-10, 34, 24],
      [34, 60, 12],
    ]),
    stops([
      [12, 8, 14],
      [8, -12, 24],
      [-12, -18, 12],
    ]),
  ]) {
    for (let pixel = 0; pixel <= table[table.length - 1]![1]; pixel += 37)
      expect(pixelAt(table, angleAt(table, pixel))).toBeCloseTo(pixel, 6);
  }
  const [x, y, z] = direction(19, 13);
  expect(angles(x * 7, y * 7, z * 7).map((a) => a.toFixed(6))).toEqual(["19.000000", "13.000000"]);
});

test("the baked village fits its own pictures", () => {
  const baked = manifest as unknown as Manifest;
  for (const layer of baked.layers) {
    expect(Math.max(...layer.cells)).toBeLessThan(
      Math.ceil(layer.width / CELL) * Math.ceil(layer.height / CELL),
    );
    for (const light of layer.lights) {
      expect(light.x + light.w).toBeLessThanOrEqual(layer.width);
      expect(light.y + light.h).toBeLessThanOrEqual(layer.height);
      expect(light.mx + light.w).toBeLessThanOrEqual(baked.mask.width);
      expect(light.my + light.h).toBeLessThanOrEqual(baked.mask.height);
    }
  }
  for (const { figure } of baked.walks) {
    const {
      rect: [u, v, w, h],
      frames,
    } = baked.figures[figure]!;
    expect(u + w * frames).toBeLessThanOrEqual(baked.atlas.width);
    expect(v + h).toBeLessThanOrEqual(baked.atlas.height);
  }
});
