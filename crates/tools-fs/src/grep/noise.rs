//! Lock files and minified output, left out of a directory search that names no glob.

pub(super) const NOISY_GLOBS: &[&str] = &[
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
