#!/usr/bin/env bun
// How long the built agent takes to move the data of an old project and to accept the result.
import { constants } from "node:fs";
import { cp, mkdir, mkdtemp, open, readdir, rm, stat, writeFile } from "node:fs/promises";
import { dirname, join, resolve } from "node:path";
import { parseArgs } from "node:util";
import { agentEnv, killAgents, startCore } from "../tests/helpers/agent-process";

const { values } = parseArgs({
  options: { source: { type: "string" }, "max-ms": { type: "string" } },
});
const maximum = values["max-ms"] === undefined ? Number.POSITIVE_INFINITY : +values["max-ms"];
if (!(maximum > 0)) throw new Error("--max-ms must be a positive number");

// Run on the repository's filesystem, since tmpfs hides fsync and copy costs.
const directory = await mkdtemp(join(dirname(import.meta.dir), ".migration-benchmark-"));
const [home, project] = [join(directory, "home"), join(directory, "project")];
const legacy = join(project, ".liquid");

async function fixture(): Promise<void> {
  const content = Buffer.alloc(4096, 0x5a);
  for (let bucket = 0; bucket < 32; bucket += 1) {
    const target = join(legacy, "objects", String(bucket));
    await mkdir(target, { recursive: true });
    await Promise.all(
      Array.from({ length: 64 }, (_, file) => writeFile(join(target, `${file}.bin`), content)),
    );
  }
  const large = await open(join(legacy, "objects", "large.bin"), "wx");
  const chunk = Buffer.alloc(1024 * 1024, 0xa5);
  for (let i = 0; i < 256; i += 1) await large.writeFile(chunk);
  await large.close();
}

async function size(root: string) {
  const entries = await readdir(root, { recursive: true, withFileTypes: true });
  const files = entries.filter((entry) => entry.isFile());
  const stats = await Promise.all(files.map((file) => stat(join(file.parentPath, file.name))));
  return { files: files.length, bytes: stats.reduce((total, { size }) => total + size, 0) };
}

try {
  await Promise.all([mkdir(home), mkdir(project)]);
  if (values.source) {
    await cp(resolve(values.source), legacy, {
      recursive: true,
      verbatimSymlinks: true,
      mode: constants.COPYFILE_FICLONE,
    });
    // This is an isolated copy. A copied live PID must not claim the fixture.
    await rm(join(legacy, "sidecar.lock"), { force: true });
  } else await fixture();
  const moved = await size(legacy);

  const core = startCore(project, agentEnv(home));
  const phase = (wanted: string) =>
    core.next(({ type, migration }) => {
      const state = migration as { phase?: string; error?: string } | undefined;
      if (type === "storage.migration" && state?.phase === "failed") throw new Error(state.error);
      return type === "storage.migration" && state?.phase === wanted;
    }, 600_000);
  await phase("required");
  const started = performance.now();
  await core.send("storage.migrate");
  await phase("complete");
  const migrated = performance.now();
  core.post({ type: "storage.accept", requestId: "accept" });
  const answer = await core.next(({ requestId }) => requestId === "accept", 600_000);
  if (answer.ok !== true) throw new Error(String(answer.error));
  const accepted = performance.now();
  const metrics = {
    migrationMs: Math.round(migrated - started),
    acceptanceMs: Math.round(accepted - migrated),
    totalMs: Math.round(accepted - started),
  };
  const ok = metrics.totalMs <= maximum;
  console.log(JSON.stringify({ ok, ...moved, ...metrics }, null, 2));
  if (!ok) process.exitCode = 1;
} finally {
  await killAgents();
  await rm(directory, { recursive: true, force: true });
}
