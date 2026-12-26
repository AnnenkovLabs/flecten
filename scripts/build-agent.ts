import { constants } from "node:fs";
import {
  copyFile,
  cp,
  mkdir,
  readFile,
  rename,
  rm,
  stat,
  utimes,
  writeFile,
} from "node:fs/promises";
import { join } from "node:path";
import { buildJs, JS_BINARY_PATH } from "./build-js";
import { zigEnv } from "./glibc";
import { rustCrates, rustNotices } from "./rust-crates";
import { rustTargetTriple } from "./rust-target";
import { agentSizeBudget, checkSize, jsSizeBudget } from "./size-budget";

export { bunBuildTarget } from "./build-js";

export const AGENT_BINARY_PATH =
  process.platform === "win32" ? "dist/flecten-agent.exe" : "dist/flecten-agent";
const targetArch = () => process.env.FLECTEN_TARGET_ARCH?.trim() || process.arch;

/** What a release carries inside: where telemetry goes and which commit it is. */
function releaseEnv(): NodeJS.ProcessEnv {
  const { env } = process;
  return {
    ...env,
    FLECTEN_BUILD_POSTHOG_API_KEY: (
      env.FLECTEN_POSTHOG_API_KEY ??
      env.POSTHOG_API_KEY ??
      ""
    ).trim(),
    FLECTEN_BUILD_POSTHOG_HOST: (
      env.FLECTEN_POSTHOG_HOST ??
      env.POSTHOG_HOST ??
      "https://eu.i.posthog.com"
    ).trim(),
    FLECTEN_BUILD_COMMIT: (env.FLECTEN_COMMIT ?? env.GITHUB_SHA ?? "").trim().slice(0, 12),
  };
}

/**
 * Puts a program in place of one that may be running. The new file takes over the name, so the
 * running one keeps its own. False when it is the same build.
 */
export async function placeBinary(built: string, path: string): Promise<boolean> {
  const { atime, mtime, size } = await stat(built);
  const placed = await stat(path).catch(() => undefined);
  if (placed?.size === size && placed.mtime.getTime() === mtime.getTime()) return false;
  await copyFile(built, `${path}.new`, constants.COPYFILE_FICLONE);
  await utimes(`${path}.new`, atime, mtime);
  if (process.platform === "win32" && placed) {
    // Windows refuses to replace a running program, but lets it be renamed.
    for await (const old of new Bun.Glob(`${path}.*.old`).scan())
      await rm(old, { force: true }).catch(() => undefined);
    await rename(path, `${path}.${Date.now()}.old`);
  }
  await rename(`${path}.new`, path);
  return true;
}

/** Compiles the core into `dist/`. The errors of the compiler go to the terminal. */
export async function buildCore({ dev = false } = {}): Promise<"failed" | "unchanged" | "built"> {
  if (!Bun.which("cargo")) {
    console.error("cargo not found. The agent is built with Rust: https://rustup.rs");
    return "failed";
  }
  const arch = targetArch();
  const triple = arch === process.arch ? undefined : rustTargetTriple(process.platform, arch);
  const release = [
    "--release",
    "--locked",
    // Windows does not come with the C runtime that a program needs otherwise.
    "--config",
    `target.'cfg(target_env = "msvc")'.rustflags = ["-C", "target-feature=+crt-static"]`,
  ];
  const zig = !dev && process.platform === "linux" && Bun.which("zig") !== null;
  const cargo = Bun.spawn(
    [
      ...["cargo", "build", "--package", "fl-agent", "--target-dir", "target"],
      ...(dev ? [] : release),
      ...(triple ? ["--target", triple] : []),
    ],
    {
      env: { ...(dev ? process.env : releaseEnv()), ...(zig ? zigEnv(arch) : {}) },
      stdout: "inherit",
      stderr: "inherit",
    },
  );
  if ((await cargo.exited) !== 0) return "failed";

  await mkdir("dist", { recursive: true });
  const name = process.platform === "win32" ? "flecten-agent.exe" : "flecten-agent";
  const built = join("target", triple ?? "", dev ? "debug" : "release", name);
  const changed = await placeBinary(built, AGENT_BINARY_PATH);
  // A debug build reads the prompts of the repository; an older copy beside it would win over them.
  await rm("dist/prompts", { recursive: true, force: true });
  if (!dev) {
    await cp("prompts", "dist/prompts", { recursive: true });
    const notices = await readFile("THIRD_PARTY_NOTICES.md", "utf8");
    await writeFile(
      "dist/THIRD_PARTY_NOTICES.md",
      `${notices.trimEnd()}\n\n${rustNotices(rustCrates(process.cwd()))}`,
    );
  }
  return changed ? "built" : "unchanged";
}

if (import.meta.main) {
  const dev = process.argv.includes("--dev");
  const [core, js] = await Promise.all([buildCore({ dev }), buildJs()]);
  if (core === "failed" || !js) process.exit(1);
  await rm("dist/module-marketplace", { recursive: true, force: true });
  console.log(`built ${AGENT_BINARY_PATH}`);

  if (!dev) {
    for (const check of [
      checkSize(
        "flecten-agent",
        (await stat(AGENT_BINARY_PATH)).size,
        agentSizeBudget(process.platform),
      ),
      checkSize(
        "flecten-js",
        (await stat(JS_BINARY_PATH)).size,
        jsSizeBudget(process.platform, targetArch()),
      ),
    ]) {
      console.log(check.message);
      if (!check.ok) process.exitCode = 1;
    }
  }
}
