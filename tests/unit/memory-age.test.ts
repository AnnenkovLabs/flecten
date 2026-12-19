import { afterEach, beforeEach, expect, test } from "bun:test";
import { memoryBody, memoryIndex } from "../../src/core/memory/render";
import type { MemoryRecord } from "../../src/core/memory/types";

const zone = process.env.TZ;
beforeEach(() => {
  process.env.TZ = "Europe/Kyiv";
});
afterEach(() => {
  if (zone === undefined) delete process.env.TZ;
  else process.env.TZ = zone;
});

const record = {
  id: "mem_1",
  key: "reports",
  revision: 2,
  status: "active",
  kind: "preference",
  summary: "Reports include revision",
  content: "Name reports with their revision.",
  reason: "Absent from project files.",
  priority: "normal",
  topics: [],
  cues: [],
  sources: [],
  createdAt: "2026-10-01T09:30:00.000Z",
  updatedAt: "2026-12-18T23:04:00.000Z",
} as unknown as MemoryRecord;

test("a memory shows its age in the directory and in the body, in the user's time", () => {
  expect(memoryIndex(record)).toContain("updated 2026-12-19");
  const body = memoryBody(record);
  expect(body).toContain("- Created: `2026-10-01 12:30`");
  expect(body).toContain("- Updated: `2026-12-19 01:04`");
  expect(body).not.toContain("- Expires:");
  expect(memoryBody({ ...record, expiresAt: "2027-01-01T00:00:00.000Z" })).toContain(
    "- Expires: `2027-01-01 02:00`",
  );
});
