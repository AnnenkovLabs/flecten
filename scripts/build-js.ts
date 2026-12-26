/** The JavaScript helper next to the core: scripts of the agent and modules. */
export const JS_BINARY_PATH =
  process.platform === "win32" ? "dist/flecten-js.exe" : "dist/flecten-js";

export function bunBuildTarget(platform: NodeJS.Platform, arch: string): string | undefined {
  const os = platform === "win32" ? "windows" : platform === "darwin" ? "darwin" : "linux";
  if (arch === "x64" || arch === "arm64") return `bun-${os}-${arch}`;
  return undefined;
}

/** Compiles `js/main.ts` into `dist/`. The errors of the bundler go to the terminal. */
export async function buildJs(): Promise<boolean> {
  const arch = process.env.FLECTEN_TARGET_ARCH?.trim() || process.arch;
  const target = arch === process.arch ? undefined : bunBuildTarget(process.platform, arch);
  const build = Bun.spawn(
    [
      "bun",
      "build",
      "--compile",
      "--minify",
      "--bytecode",
      // Leaves out the bundler, test runner and package manager of the bun command, about 70 MiB.
      "--trim",
      // playwright-core asks for it only for a protocol Flecten never uses.
      "--external",
      "chromium-bidi/*",
      ...(target ? [`--target=${target}`] : []),
      "js/main.ts",
      "--outfile",
      JS_BINARY_PATH,
    ],
    { stdout: "inherit", stderr: "inherit" },
  );
  if ((await build.exited) !== 0) return false;
  console.log(`built ${JS_BINARY_PATH}`);
  return true;
}

if (import.meta.main && !(await buildJs())) process.exit(1);
