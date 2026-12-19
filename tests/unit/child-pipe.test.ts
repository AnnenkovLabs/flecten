import { afterEach, describe, expect, test } from "bun:test";
import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";

const dirs: string[] = [];
const host = join(import.meta.dir, "..", "fixtures", "child-pipe-host.ts");

afterEach(async () => {
  await Promise.all(dirs.splice(0).map((dir) => rm(dir, { recursive: true, force: true })));
});

async function runHost(scenario: string) {
  const cwd = await mkdtemp(join(tmpdir(), "flecten-child-pipe-"));
  dirs.push(cwd);
  const proc = Bun.spawn([process.execPath, "run", host, scenario, cwd], {
    cwd,
    stdout: "pipe",
    stderr: "pipe",
  });
  const [stdout, stderr, exitCode] = await Promise.all([
    new Response(proc.stdout).text(),
    new Response(proc.stderr).text(),
    proc.exited,
  ]);
  return { stdout: stdout.trim(), stderr: stderr.trim(), exitCode };
}

describe("the agent process outlives a child that stops reading its stdin", () => {
  test("batch_exec killed by its timeout with parallel replies in flight", async () => {
    const run = await runHost("timeout");
    expect(run).toMatchObject({ stderr: "", exitCode: 0 });
    expect(JSON.parse(run.stdout)).toEqual({
      ok: false,
      error: "batch_exec timed out after 1000ms.",
    });
  }, 20_000);

  test("batch_exec script that exits with parallel replies in flight", async () => {
    const run = await runHost("early-exit");
    expect(run).toMatchObject({ stderr: "", exitCode: 0 });
    expect(JSON.parse(run.stdout)).toEqual({ ok: true });
  }, 20_000);

  test("language server that exits without reading a large document", async () => {
    const run = await runHost("lsp-exit");
    expect(run).toMatchObject({ stderr: "", exitCode: 0 });
    expect(JSON.parse(run.stdout)).toEqual({ answered: false });
  }, 20_000);

  test("daemon runtime that dies with commands in flight", async () => {
    const run = await runHost("runtime-exit");
    expect(run).toMatchObject({ stderr: "", exitCode: 0 });
    expect(JSON.parse(run.stdout)).toEqual({ code: 3 });
  }, 20_000);
});
