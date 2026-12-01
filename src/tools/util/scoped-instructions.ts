import { readdir } from "node:fs/promises";
import { dirname, join, resolve } from "node:path";
import { canonicalPath } from "../../util/canonical-path";
import { displayPath, isInside } from "./paths";

const INSTRUCTION_NAMES = ["AGENTS.md", "CLAUDE.md"] as const;
const RULE_DIRS = [".flecten/rules", ".claude/rules"] as const;
const MAX_RULE_BYTES = 16 * 1024;

export interface ParsedRuleFile {
  readonly paths: readonly string[];
  readonly body: string;
}

/** Parses optional YAML frontmatter with `paths:` glob list (zero regexes). */
export function parseRuleFrontmatter(text: string): ParsedRuleFile {
  const normalized = text.replaceAll("\r\n", "\n");
  if (!normalized.startsWith("---\n")) return { paths: [], body: normalized.trim() };
  const closeAt = normalized.indexOf("\n---", 4);
  if (closeAt < 0) return { paths: [], body: normalized.trim() };
  const header = normalized.slice(4, closeAt);
  const afterClose = normalized.indexOf("\n", closeAt + 4);
  const body = (afterClose < 0 ? "" : normalized.slice(afterClose + 1)).trim();

  const paths: string[] = [];
  let inPaths = false;
  for (const rawLine of header.split("\n")) {
    const trimmed = rawLine.trim();
    if (trimmed.length === 0 || trimmed.startsWith("#")) continue;
    if (trimmed.startsWith("paths:")) {
      inPaths = true;
      const inline = trimmed.slice("paths:".length).trim();
      if (inline.startsWith("[") && inline.endsWith("]")) {
        inPaths = false;
        for (const item of inline.slice(1, -1).split(",")) {
          const clean = stripQuotes(item.trim());
          if (clean.length > 0) paths.push(clean);
        }
      } else if (inline.length > 0) {
        inPaths = false;
        const clean = stripQuotes(inline);
        if (clean.length > 0) paths.push(clean);
      }
      continue;
    }
    if (inPaths) {
      if (trimmed.startsWith("- ")) {
        const clean = stripQuotes(trimmed.slice(2).trim());
        if (clean.length > 0) paths.push(clean);
      } else if (!rawLine.startsWith(" ") && !rawLine.startsWith("\t")) {
        inPaths = false;
      }
    }
  }
  return { paths, body };
}

function stripQuotes(value: string): string {
  if (
    value.length >= 2 &&
    ((value.startsWith('"') && value.endsWith('"')) ||
      (value.startsWith("'") && value.endsWith("'")))
  ) {
    return value.slice(1, -1).trim();
  }
  return value;
}

async function readBounded(path: string): Promise<string | undefined> {
  const file = Bun.file(path);
  if (!(await file.exists())) return undefined;
  try {
    const buf = await file.slice(0, MAX_RULE_BYTES + 1).arrayBuffer();
    const truncated = buf.byteLength > MAX_RULE_BYTES;
    const text = new TextDecoder().decode(truncated ? buf.slice(0, MAX_RULE_BYTES) : buf).trim();
    if (!text) return undefined;
    return truncated
      ? `${text}\n\n[Truncated at ${MAX_RULE_BYTES} bytes; use read on ${path} to inspect the rest]`
      : text;
  } catch {
    return undefined;
  }
}

export interface ScopedInstructionNotice {
  readonly path: string;
  readonly text: string;
}

/**
 * Lazily discovers subdirectory AGENTS.md/CLAUDE.md files along the path from `filePath` up to
 * `cwd` (excluding root `cwd`, which loads at startup) and any path-scoped `.flecten/rules/*.md`
 * or `.claude/rules/*.md` matching `filePath`.
 */
export async function discoverScopedInstructionsForFile(
  cwd: string,
  filePath: string,
  markSeen: (canonicalFile: string) => boolean,
): Promise<ScopedInstructionNotice[]> {
  if (!isInside(cwd, filePath)) return [];
  const rootCanonical = canonicalPath(cwd);
  const rel = displayPath(cwd, filePath).replaceAll("\\", "/");
  const notices: ScopedInstructionNotice[] = [];

  // 1. Walk ancestor directories between filePath and cwd (excluding root cwd).
  const dirs: string[] = [];
  let cursor = canonicalPath(dirname(filePath));
  for (let depth = 0; depth < 16; depth += 1) {
    if (cursor === rootCanonical || !isInside(rootCanonical, cursor)) break;
    dirs.push(cursor);
    const parent = dirname(cursor);
    if (parent === cursor) break;
    cursor = parent;
  }
  dirs.reverse();
  for (const dir of dirs) {
    for (const name of INSTRUCTION_NAMES) {
      const candidate = canonicalPath(join(dir, name));
      const text = await readBounded(candidate);
      if (!text) continue;
      if (!markSeen(candidate)) continue;
      notices.push({ path: displayPath(cwd, candidate), text });
    }
  }

  // 2. Check path-scoped rules in .flecten/rules/*.md and .claude/rules/*.md.
  for (const ruleDirRel of RULE_DIRS) {
    const ruleDir = resolve(cwd, ruleDirRel);
    let entries: string[];
    try {
      entries = (await readdir(ruleDir)).filter((name) => name.endsWith(".md")).sort();
    } catch {
      continue;
    }
    for (const name of entries) {
      const candidate = canonicalPath(join(ruleDir, name));
      const raw = await readBounded(candidate);
      if (!raw) continue;
      const parsed = parseRuleFrontmatter(raw);
      if (parsed.paths.length === 0 || parsed.body.length === 0) continue;
      const matched = parsed.paths.some((pattern) => {
        try {
          return new Bun.Glob(pattern).match(rel);
        } catch {
          return false;
        }
      });
      if (!matched) continue;
      if (!markSeen(candidate)) continue;
      notices.push({ path: displayPath(cwd, candidate), text: parsed.body });
    }
  }

  return notices;
}
