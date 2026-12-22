import { copyFile, mkdir, rm, stat } from "node:fs/promises";
import { join, resolve } from "node:path";
import { rustTargetTriple } from "./build-native";

const root = resolve(import.meta.dir, "..");
const cwd = join(root, "flamewake");
const name = process.platform === "win32" ? "flecten-flamewake.exe" : "flecten-flamewake";
const arch = process.env.FLECTEN_TARGET_ARCH?.trim();
const target = arch && arch !== process.arch ? rustTargetTriple(process.platform, arch) : undefined;

const dist = join(root, "dist");
const output = join(dist, name);

// The engine in dist always comes from this source: a failed build leaves none instead of an older one.
await rm(output, { force: true });
try {
  if (!Bun.which("cargo")) throw new Error("cargo not found");
  const build = Bun.spawnSync({
    cmd: ["cargo", "build", "--release", "--locked", ...(target ? ["--target", target] : [])],
    cwd,
    stdout: "inherit",
    stderr: "inherit",
  });
  if (!build.success)
    throw new Error(
      `cargo build exited with ${build.exitCode}. docs/RELEASE.md lists the system packages it needs.`,
    );

  await mkdir(dist, { recursive: true });
  await copyFile(join(cwd, "target", target ?? "", "release", name), output);
  console.log(`built ${output} (${(await stat(output)).size} bytes)`);
} catch (error) {
  if (!process.argv.includes("--optional")) throw error;
  console.warn(`FLAMEWAKE IS NOT IN THIS BUILD: ${error instanceof Error ? error.message : error}`);
}
