const NOISY_BASENAMES = new Set([
  "package-lock.json",
  "bun.lock",
  "bun.lockb",
  "yarn.lock",
  "pnpm-lock.yaml",
  "cargo.lock",
  "poetry.lock",
  "gemfile.lock",
  "composer.lock",
  "pipfile.lock",
  "uv.lock",
]);

const NOISY_SUFFIXES = [".min.js", ".min.mjs", ".min.cjs", ".min.css", ".js.map", ".css.map"];

/** Ripgrep exclusion globs applied only when searching directories without an explicit glob. */
export const NOISY_RIPGREP_GLOBS: readonly string[] = [
  "!**/package-lock.json",
  "!**/bun.lock",
  "!**/bun.lockb",
  "!**/yarn.lock",
  "!**/pnpm-lock.yaml",
  "!**/Cargo.lock",
  "!**/poetry.lock",
  "!**/Gemfile.lock",
  "!**/composer.lock",
  "!**/Pipfile.lock",
  "!**/uv.lock",
  "!**/*.min.js",
  "!**/*.min.mjs",
  "!**/*.min.cjs",
  "!**/*.min.css",
  "!**/*.js.map",
  "!**/*.css.map",
];

export function isNoisySearchFile(relativePath: string): boolean {
  const slash = relativePath.lastIndexOf("/");
  const name = (slash >= 0 ? relativePath.slice(slash + 1) : relativePath).toLowerCase();
  if (NOISY_BASENAMES.has(name)) return true;
  return NOISY_SUFFIXES.some((suffix) => name.endsWith(suffix));
}
