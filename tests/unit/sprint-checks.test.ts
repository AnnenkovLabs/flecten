import { afterEach, expect, test } from "bun:test";
import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { prepareSessionPreflight, sessionLoopExtras } from "../../src/core/session/loop-extras";
import type { SessionOptions } from "../../src/core/session/options";
import type { FileDiagnostics } from "../../src/tools/diagnostics/types";
import { ReadTracker } from "../../src/tools/util/read-tracker";

const dirs: string[] = [];
afterEach(async () => {
  for (const dir of dirs.splice(0)) await rm(dir, { recursive: true, force: true });
});

test("a sprint runs neither the project check nor the diff critic", async () => {
  const cwd = await mkdtemp(join(tmpdir(), "sprint-checks-"));
  dirs.push(cwd);
  await Bun.write(join(cwd, "package.json"), JSON.stringify({ scripts: { test: "bun test" } }));
  const options = {
    cwd,
    context: {},
    loop: {},
    preflight: true,
    shadowVerify: true,
    critic: true,
  } as unknown as SessionOptions;
  const check = async (pace: "standard" | "sprint") =>
    (
      await prepareSessionPreflight(
        options,
        [],
        false,
        "Fix it",
        new ReadTracker(),
        {} as FileDiagnostics,
        pace,
      )
    ).shadowCheckCommand;
  expect(await check("standard")).toBeString();
  expect(await check("sprint")).toBeUndefined();
  expect(sessionLoopExtras(options, false, "standard").critic).toBe(true);
  expect(sessionLoopExtras(options, false, "sprint").critic).toBeUndefined();
});
