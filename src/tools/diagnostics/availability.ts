import { type Dirent, existsSync, readdirSync } from "node:fs";
import { extname, join } from "node:path";

const MAX_SCAN_ENTRIES = 600;
const MAX_SCAN_MS = 40;
const MAX_SCAN_DEPTH = 3;

const SKIP_DIRS = new Set([
  ".git",
  "node_modules",
  "dist",
  "build",
  ".flecten",
  "target",
  "vendor",
  ".venv",
  "__pycache__",
  ".next",
  ".turbo",
  "coverage",
]);

const PRIORITY_DIRS = new Set(["src", "lib", "app", "pkg", "cmd", "packages", "tests", "test"]);

const TS_JS_EXTS = [".ts", ".tsx", ".mts", ".cts", ".js", ".jsx", ".mjs", ".cjs"];
const CPP_EXTS = [".c", ".h", ".cpp", ".cc", ".cxx", ".hpp", ".hh", ".hxx"];

export interface AvailabilityDeps {
  which?: (name: string) => string | null;
  exists?: (path: string) => boolean;
}

function collectWorkspaceExtensions(cwd: string): Set<string> {
  const extensions = new Set<string>();
  const started = performance.now();
  const queue: Array<{ dir: string; depth: number }> = [{ dir: cwd, depth: 0 }];
  let visited = 0;

  while (queue.length > 0 && visited < MAX_SCAN_ENTRIES) {
    if (performance.now() - started >= MAX_SCAN_MS) break;
    const current = queue.shift();
    if (!current) break;
    let entries: Dirent[];
    try {
      entries = readdirSync(current.dir, { withFileTypes: true });
    } catch {
      continue;
    }

    const prioritySubdirs: string[] = [];
    const regularSubdirs: string[] = [];

    for (const entry of entries) {
      visited += 1;
      if (entry.isDirectory()) {
        if (current.depth < MAX_SCAN_DEPTH && !SKIP_DIRS.has(entry.name)) {
          const next = join(current.dir, entry.name);
          if (current.depth === 0 && PRIORITY_DIRS.has(entry.name)) {
            prioritySubdirs.push(next);
          } else {
            regularSubdirs.push(next);
          }
        }
      } else if (entry.isFile()) {
        const ext = extname(entry.name).toLowerCase();
        if (ext.length > 0) extensions.add(ext);
      }
      if (visited >= MAX_SCAN_ENTRIES) break;
    }

    for (const dir of prioritySubdirs) queue.push({ dir, depth: current.depth + 1 });
    for (const dir of regularSubdirs) queue.push({ dir, depth: current.depth + 1 });
  }

  return extensions;
}

function hasAnyExtension(found: Set<string>, targets: readonly string[]): boolean {
  return targets.some((ext) => found.has(ext));
}

function hasTsServer(
  cwd: string,
  which: (name: string) => string | null,
  exists: (p: string) => boolean,
): boolean {
  const hasConfig = exists(join(cwd, "tsconfig.json")) || exists(join(cwd, "jsconfig.json"));
  if (!hasConfig) return false;
  const localScript = join(cwd, "node_modules", "typescript", "lib", "tsserver.js");
  if (exists(localScript) && (which("node") !== null || which("bun") !== null)) {
    return true;
  }
  return which("tsserver") !== null;
}

/**
 * Checks whether at least one matching language server binary (or local tsserver)
 * exists for the source languages detected in `cwd`.
 */
export function hasAvailableLanguageServer(
  cwd: string,
  enableServers: boolean,
  deps: AvailabilityDeps = {},
): boolean {
  if (!enableServers) return false;
  const which = deps.which ?? ((name: string) => Bun.which(name));
  const exists = deps.exists ?? existsSync;
  const exts = collectWorkspaceExtensions(cwd);
  if (exts.size === 0) return false;

  if (hasAnyExtension(exts, TS_JS_EXTS)) {
    if (hasTsServer(cwd, which, exists) || which("typescript-language-server") !== null) {
      return true;
    }
  }
  if (
    exts.has(".py") &&
    (which("basedpyright-langserver") !== null || which("pyright-langserver") !== null)
  ) {
    return true;
  }
  if (exts.has(".go") && exists(join(cwd, "go.mod")) && which("gopls") !== null) {
    return true;
  }
  if (exts.has(".rs") && exists(join(cwd, "Cargo.toml")) && which("rust-analyzer") !== null) {
    return true;
  }
  if (hasAnyExtension(exts, CPP_EXTS) && which("clangd") !== null) {
    return true;
  }
  if (exts.has(".svelte") && which("svelteserver") !== null) {
    return true;
  }
  if (exts.has(".zig") && which("zls") !== null) {
    return true;
  }
  if (exts.has(".rb") && which("solargraph") !== null) {
    return true;
  }
  if (exts.has(".php") && which("intelephense") !== null) {
    return true;
  }
  return false;
}
