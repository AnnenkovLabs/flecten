import { describe, expect, test } from "bun:test";
import { mkdir, mkdtemp, readFile, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { buildStartupRepoMap } from "../../src/core/repo-map";
import { sessionToolsForRun } from "../../src/core/session/available-tools";
import { runEdit } from "../../src/tools/edit/run";
import { editSpec } from "../../src/tools/edit/schema";
import { ToolRegistry } from "../../src/tools/registry";
import { defineTool } from "../../src/tools/types";
import { hashLine } from "../../src/tools/util/hashline";
import { ReadTracker } from "../../src/tools/util/read-tracker";

const LIMITS = {
  maxOutputBytes: 50_000,
  maxOutputLines: 2_000,
  bashTimeoutMs: 120_000,
  readLimitLines: 2_000,
};

describe("startup repo map", () => {
  test("ranks sources, lists scripts and skips dependencies", async () => {
    const dir = await mkdtemp(join(tmpdir(), "flecten-map-"));
    await mkdir(join(dir, "src"), { recursive: true });
    await mkdir(join(dir, "node_modules", "dep"), { recursive: true });
    await writeFile(
      join(dir, "package.json"),
      JSON.stringify({ scripts: { test: "bun test", build: "x" } }),
    );
    await writeFile(join(dir, "src", "main.py"), "def run(a):\n    return a\n");
    await writeFile(join(dir, "node_modules", "dep", "index.py"), "def hidden():\n    pass\n");
    const map = await buildStartupRepoMap(dir, { maxTokens: 400 });
    expect(map).toContain("## Repository Map");
    expect(map).toContain("Package scripts: test, build");
    expect(map).toContain("src/main.py: run");
    expect(map).not.toContain("node_modules");
  });
  test("returns nothing for a folder without sources", async () => {
    const dir = await mkdtemp(join(tmpdir(), "flecten-map-empty-"));
    expect(await buildStartupRepoMap(dir)).toBeUndefined();
  });
});

describe("hashline edits", () => {
  test("edit applies hashEdits copied from hashline read output", async () => {
    const dir = await mkdtemp(join(tmpdir(), "flecten-hash-"));
    const path = join(dir, "a.txt");
    const body = "one\ntwo\nthree\n";
    await writeFile(path, body);
    const reads = new ReadTracker();
    reads.record(path, body);
    const start = `2:${hashLine("two")}`;
    const result = await runEdit(
      { path: "a.txt", hashEdits: [{ op: "replace", start, content: "TWO" }] },
      { cwd: dir, reads },
    );
    expect(result.ok).toBe(true);
    expect(result.output).toContain("1 hashline edit(s)");
    expect(await readFile(path, "utf8")).toBe("one\nTWO\nthree\n");
    const stale = await runEdit(
      { path: "a.txt", hashEdits: [{ op: "delete", start }] },
      { cwd: dir, reads },
    );
    expect(stale.ok).toBe(false);
    expect(stale.error).toContain("stale");
  });
  test("only empirically calibrated hashline models see the hashEdits parameter", () => {
    const registry = () =>
      new ToolRegistry([defineTool({ ...editSpec, mutating: true, execute: runEdit })], {
        limits: LIMITS,
      });
    const edit = (model: string) =>
      sessionToolsForRun(registry(), { cwd: "/tmp", hasMemory: true, model })
        .specs()
        .find((spec) => spec.name === "edit");
    const props = (model: string) =>
      (edit(model)?.parameters as { properties?: Record<string, unknown> } | undefined)
        ?.properties ?? {};
    expect("hashEdits" in props("claude-sonnet-4")).toBe(false);
    expect("hashEdits" in props("deepseek-chat")).toBe(false);
    expect("hashEdits" in props("glm-5.3")).toBe(true);
    expect("hashEdits" in props("qwen3-coder")).toBe(true);
    expect(edit("glm-5.3")?.description).toContain("LINE:HH");
  });
});
