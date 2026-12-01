import { describe, expect, test } from "bun:test";
import { mkdtemp, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { computeRippleChecklist } from "../../src/tools/diagnostics/ripple";

async function project(): Promise<string> {
  const dir = await mkdtemp(join(tmpdir(), "flecten-ripple-"));
  await writeFile(join(dir, "lib.py"), "def total(a, b):\n    return a + b\n");
  await writeFile(join(dir, "app.py"), "from lib import total\nprint(total(1))\n");
  return dir;
}

describe("unvisited callers checklist", () => {
  test("lists callers of a changed signature", async () => {
    const cwd = await project();
    const checklist = await computeRippleChecklist({
      cwd,
      filePath: join(cwd, "lib.py"),
      before: "def total(a):\n    return a\n",
      after: "def total(a, b):\n    return a + b\n",
    });
    expect(checklist).toContain("Unvisited Callers Checklist");
    expect(checklist).toContain("app.py:2");
  });
  test("leaves out callers the model already read", async () => {
    const cwd = await project();
    const checklist = await computeRippleChecklist({
      cwd,
      filePath: join(cwd, "lib.py"),
      before: "def total(a):\n    return a\n",
      after: "def total(a, b):\n    return a + b\n",
      visited: () => true,
    });
    expect(checklist).toBeUndefined();
  });
  test("stays quiet when no signature changed", async () => {
    const cwd = await project();
    const checklist = await computeRippleChecklist({
      cwd,
      filePath: join(cwd, "lib.py"),
      before: "def total(a, b):\n    return a + b\n",
      after: "def total(a, b):\n    return b + a\n",
    });
    expect(checklist).toBeUndefined();
  });
});
