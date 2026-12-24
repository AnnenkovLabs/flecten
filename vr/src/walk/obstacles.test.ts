import { expect, test } from "bun:test";
import { TABLE } from "../room/layout";
import { clearance, landing, slide } from "./obstacles";

test("walking into the table and the walls slides along them", () => {
  const at = { x: -0.4, z: 0.1 };
  const next = { x: 0, z: 0 };
  // Diagonally into the near edge of the table for two seconds.
  for (let i = 0; i < 144; i++) {
    slide(at, { x: at.x + 0.008, z: at.z - 0.008 }, next);
    Object.assign(at, next);
    expect(clearance(at.x, at.z)).toBeGreaterThan(-0.002);
  }
  expect(at.x).toBeGreaterThan(0.5);
  for (let i = 0; i < 600; i++) {
    slide(at, { x: at.x + 0.02, z: at.z + 0.01 }, next);
    Object.assign(at, next);
  }
  expect(clearance(at.x, at.z)).toBeGreaterThan(-0.002);
  expect(at.x).toBeLessThan(2.25);
});

test("a laser on a blocked place lands beside it, or nowhere", () => {
  const spot = { x: 0, z: 0 };
  expect(landing(0, TABLE.z + TABLE.halfD + 0.05, spot)).toBe(true);
  expect(clearance(spot.x, spot.z)).toBeGreaterThan(-0.002);
  expect(landing(TABLE.x, TABLE.z, spot)).toBe(false);
  expect(landing(0, 3, spot)).toBe(false);
});
