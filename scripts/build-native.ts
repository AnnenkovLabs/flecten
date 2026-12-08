import { copyFile, mkdir, stat } from "node:fs/promises";
import { dirname, join, resolve } from "node:path";

const REPO_ROOT = resolve(import.meta.dir, "..");
const MANIFEST = join(REPO_ROOT, "native", "Cargo.toml");
export const NATIVE_ADDON_PATH = join(REPO_ROOT, "dist", "flecten-native.node");

function libraryFileName(platform = process.platform): string {
  if (platform === "win32") return "flecten_native.dll";
  if (platform === "darwin") return "libflecten_native.dylib";
  return "libflecten_native.so";
}

export async function buildNativeAddon(options: { optional?: boolean } = {}): Promise<boolean> {
  if (!Bun.which("cargo")) {
    if (options.optional) {
      console.warn("cargo not found; skipping native addon build (using TypeScript fallback)");
      return false;
    }
    throw new Error("cargo is required to build native/flecten-native");
  }

  const build = Bun.spawnSync({
    cmd: ["cargo", "build", "--release", "--manifest-path", MANIFEST],
    cwd: REPO_ROOT,
    stdout: "inherit",
    stderr: "inherit",
  });
  if (!build.success) {
    if (options.optional) return false;
    process.exit(build.exitCode ?? 1);
  }

  const built = join(REPO_ROOT, "native", "target", "release", libraryFileName());
  await mkdir(dirname(NATIVE_ADDON_PATH), { recursive: true });
  await copyFile(built, NATIVE_ADDON_PATH);
  const sizeKb = ((await stat(NATIVE_ADDON_PATH)).size / 1024).toFixed(0);
  console.log(`built ${NATIVE_ADDON_PATH} (${sizeKb} KiB)`);
  return true;
}

if (import.meta.main) {
  const optional = process.argv.includes("--optional");
  await buildNativeAddon({ optional });
}
