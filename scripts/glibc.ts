// Which glibc a Linux program needs, and how a release is built for an old one.
import { resolve } from "node:path";
import { rustTargetTriple } from "./rust-target";

/** Debian 10, Ubuntu 20.04 and RHEL 8 have it or a newer one. */
export const OLDEST_GLIBC = "2.28";

const byVersion = new Intl.Collator("en", { numeric: true }).compare;

/** Makes cargo compile C and link with zig, for `OLDEST_GLIBC` instead of the one of this machine. */
export function zigEnv(arch: string): Record<string, string> {
  const triple = rustTargetTriple("linux", arch);
  if (!triple) return {};
  const variable = triple.replaceAll("-", "_");
  const compiler = resolve(import.meta.dir, "zig-cc.sh");
  return {
    FLECTEN_ZIG_TARGET: `${triple.split("-")[0]}-linux-gnu.${OLDEST_GLIBC}`,
    [`CC_${variable}`]: compiler,
    [`CARGO_TARGET_${variable.toUpperCase()}_LINKER`]: compiler,
  };
}

/** The newest glibc among the version references that `objdump -p` lists. */
export function newestGlibc(headers: string): string | undefined {
  return headers
    .split(/\s+/)
    .filter((word) => word.startsWith("GLIBC_2."))
    .map((word) => word.slice("GLIBC_".length))
    .sort(byVersion)
    .at(-1);
}

/** Throws when the program would not start on the oldest supported system. */
export function checkGlibc(path: string, headers?: string): string | undefined {
  const needed = newestGlibc(headers ?? programHeaders(path));
  if (needed && byVersion(needed, OLDEST_GLIBC) > 0)
    throw new Error(
      `${path} needs glibc ${needed}, but a release must start with ${OLDEST_GLIBC}. Install zig and run bun run build:agent again.`,
    );
  return needed;
}

function programHeaders(path: string): string {
  const run = Bun.spawnSync(["objdump", "-p", path], { stdout: "pipe", stderr: "inherit" });
  if (!run.success) throw new Error(`objdump cannot read ${path}`);
  return run.stdout.toString();
}
