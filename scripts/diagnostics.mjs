#!/usr/bin/env bun
import { spawn } from "node:child_process";
import { mkdir, mkdtemp, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { createInterface } from "node:readline";
import { resolveAgentLaunch } from "../shell/agent-process.mjs";

function argument(name, fallback) {
  const index = process.argv.indexOf(`--${name}`);
  const value = index >= 0 ? process.argv[index + 1] : undefined;
  return value === undefined || value.startsWith("--") ? fallback : value;
}

function gitCommit(cwd) {
  const result = Bun.spawnSync(["git", "rev-parse", "HEAD"], {
    cwd,
    stdout: "pipe",
    stderr: "pipe",
  });
  if (result.exitCode !== 0) return "unknown";
  return result.stdout.toString().trim() || "unknown";
}

const cwd = process.cwd();
const now = new Date();
const defaultOut = join(cwd, ".flecten", "diagnostics", now.toISOString().replace(/[:.]/g, "-"));
const output = resolve(argument("out", defaultOut));
const format = argument("format", "directory");
if (format !== "directory" && format !== "tar") {
  console.error("usage: bun scripts/diagnostics.mjs [--out path] [--format directory|tar]");
  process.exit(2);
}

/** The bundle of `Settings > About`, from a runtime of this folder. */
async function exportBundle() {
  const config = argument("config");
  const launch = resolveAgentLaunch({
    repoRoot: resolve(import.meta.dir, ".."),
    explicitBin: process.env.FLECTEN_AGENT_BIN,
  });
  const child = spawn(launch.command, launch.args, {
    cwd,
    env: {
      ...process.env,
      DO_NOT_TRACK: "1",
      FLECTEN_CWD: cwd,
      FLECTEN_COMMIT: gitCommit(cwd),
      ...(config ? { FLECTEN_CONFIG: resolve(config) } : {}),
    },
    stdio: ["pipe", "pipe", "inherit"],
    ...launch.options,
  });
  const timer = setTimeout(() => child.kill(), 30_000);
  const request = { type: "diagnostics.export", requestId: "bundle" };
  let asked = false;
  try {
    for await (const line of createInterface({ input: child.stdout })) {
      const message = JSON.parse(line);
      if (message.type === "status" && !asked) {
        asked = true;
        child.stdin.write(`${JSON.stringify(request)}\n`);
      }
      if (message.type === "error" && !asked) throw new Error(message.message);
      if (message.type === "storage.migration" && message.migration.phase === "required")
        throw new Error("Open Flecten once to move the data of this folder, then try again.");
      if (message.type !== "response" || message.requestId !== request.requestId) continue;
      if (!message.ok) throw new Error(message.error);
      return message.diagnostics;
    }
    throw new Error("The agent ended without a bundle.");
  } finally {
    clearTimeout(timer);
    child.stdin.end();
  }
}

const { path, report } = await exportBundle();
await rm(path, { force: true });

async function writeBundle(directory) {
  await mkdir(directory, { recursive: true });
  await writeFile(
    join(directory, "diagnostics.json"),
    `${JSON.stringify(report, null, 2)}\n`,
    "utf8",
  );
}

if (format === "directory") {
  await writeBundle(output);
  console.log(join(output, "diagnostics.json"));
} else {
  const temporary = await mkdtemp(join(tmpdir(), "flecten-diagnostics-"));
  try {
    await writeBundle(temporary);
    await mkdir(dirname(output), { recursive: true });
    const tar = Bun.spawnSync(["tar", "-cf", output, "-C", temporary, "."], {
      stdout: "pipe",
      stderr: "pipe",
    });
    if (tar.exitCode !== 0) {
      throw new Error(`tar failed: ${tar.stderr.toString().trim()}`);
    }
    console.log(output);
  } finally {
    await rm(temporary, { recursive: true, force: true });
  }
}
