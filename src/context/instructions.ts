import { existsSync } from "node:fs";
import { readdir } from "node:fs/promises";
import { homedir } from "node:os";
import { dirname, join, parse, resolve } from "node:path";
import instructionDiscovery from "../../prompts/project-instruction-discovery.md" with {
  type: "text",
};
import instructionLimit from "../../prompts/project-instruction-limit.md" with { type: "text" };
import { parseRuleFrontmatter } from "../tools/util/scoped-instructions";
import { canonicalPath } from "../util/canonical-path";
import { oneLine } from "../util/text";
import { discoverNestedInstructions } from "./instruction-discovery";

export type InstructionKind = "managed" | "user" | "project" | "local" | "nested";

export interface InstructionSource {
  readonly kind: InstructionKind;
  readonly path: string;
  readonly text: string;
}

export interface InstructionConflict {
  readonly heading: string;
  readonly paths: readonly [string, string];
}

export interface InstructionBundle {
  readonly sources: readonly InstructionSource[];
  readonly text: string;
  readonly conflicts: readonly InstructionConflict[];
}

export interface InstructionLocations {
  readonly managed?: readonly string[];
  readonly user?: readonly string[];
  readonly project?: readonly string[];
  readonly local?: readonly string[];
  readonly nested?: boolean;
  readonly nestedMaxDepth?: number;
  readonly nestedMaxFiles?: number;
}

const DEFAULT_NESTED_DEPTH = 3;
const DEFAULT_NESTED_FILES = 32;
const MAX_INSTRUCTION_BYTES = 65_536;
const MAX_IMPORTS_PER_FILE = 8;

interface DefaultInstructionLocations {
  readonly managed: readonly string[];
  readonly user: readonly string[];
  readonly project: readonly string[];
  readonly local: readonly string[];
  readonly nested: boolean;
  readonly nestedMaxDepth: number;
  readonly nestedMaxFiles: number;
}

function ancestorProjectFiles(cwd: string): string[] {
  const dirs: string[] = [];
  let cursor = resolve(cwd);
  const { root } = parse(cursor);
  let foundGit = false;
  for (let depth = 0; depth < 8; depth += 1) {
    dirs.push(cursor);
    if (existsSync(join(cursor, ".git"))) {
      foundGit = true;
      break;
    }
    if (cursor === root) break;
    const parent = dirname(cursor);
    if (parent === cursor) break;
    cursor = parent;
  }
  // Only walk parent directories when inside a git repo so broad parent folders never bleed in.
  const scopeDirs = foundGit ? dirs.reverse() : [resolve(cwd)];
  const files: string[] = [];
  for (const dir of scopeDirs) {
    files.push(join(dir, "AGENTS.md"), join(dir, "CLAUDE.md"));
  }
  return files;
}

export function defaultInstructionLocations(cwd: string): DefaultInstructionLocations {
  const home = homedir();
  const managed =
    process.platform === "win32"
      ? [
          join(process.env.ProgramData ?? "C:\\ProgramData", "Liquid", "AGENTS.md"),
          join(process.env.ProgramData ?? "C:\\ProgramData", "Flecten", "AGENTS.md"),
        ]
      : process.platform === "darwin"
        ? [
            "/Library/Application Support/Liquid/AGENTS.md",
            "/etc/liquid/AGENTS.md",
            "/Library/Application Support/Flecten/AGENTS.md",
            "/etc/flecten/AGENTS.md",
          ]
        : ["/etc/liquid/AGENTS.md", "/etc/flecten/AGENTS.md"];
  return {
    managed,
    user: [
      join(home, ".config", "liquid", "AGENTS.md"),
      join(home, ".liquid", "AGENTS.md"),
      join(home, ".config", "flecten", "AGENTS.md"),
      join(home, ".flecten", "AGENTS.md"),
    ],
    project: ancestorProjectFiles(cwd),
    local: [join(cwd, "AGENTS.local.md"), join(cwd, "CLAUDE.local.md")],
    nested: false,
    nestedMaxDepth: DEFAULT_NESTED_DEPTH,
    nestedMaxFiles: DEFAULT_NESTED_FILES,
  };
}

async function readTextFile(
  path: string,
  budget: { remaining: number; limited: boolean },
  allowTruncate = true,
): Promise<string | undefined> {
  if (budget.remaining <= 0) {
    budget.limited = true;
    return undefined;
  }
  const file = Bun.file(path);
  if (!(await file.exists())) return undefined;
  let bytes: ArrayBuffer;
  try {
    bytes = await file.slice(0, budget.remaining + 1).arrayBuffer();
  } catch {
    return undefined;
  }
  if (bytes.byteLength > budget.remaining) {
    budget.limited = true;
    if (!allowTruncate) return undefined;
    const truncated = new TextDecoder()
      .decode(new Uint8Array(bytes, 0, budget.remaining))
      .trimEnd();
    budget.remaining = 0;
    if (truncated.length === 0) return undefined;
    return `${truncated}\n\n[Instruction file truncated at startup budget; use read on ${path} to inspect the rest.]`;
  }
  const text = new TextDecoder().decode(bytes).trim();
  if (text.length === 0) return undefined;
  budget.remaining = Math.max(0, budget.remaining - Buffer.byteLength(text));
  return text;
}

async function expandImports(
  baseFile: string,
  text: string,
  seen: Set<string>,
  budget: { remaining: number; limited: boolean },
): Promise<string> {
  const baseDir = dirname(baseFile);
  const lines = text.split("\n");
  const extra: string[] = [];
  let imports = 0;
  for (const line of lines) {
    if (imports >= MAX_IMPORTS_PER_FILE || budget.remaining <= 0) break;
    const trimmed = line.trim();
    if (!trimmed.startsWith("@") || trimmed.length < 3 || trimmed.includes(" ")) continue;
    const rel = trimmed.slice(1);
    if (rel.startsWith("/") || rel.startsWith("~") || rel.includes("..")) continue;
    const target = canonicalPath(join(baseDir, rel));
    if (seen.has(target)) continue;
    const imported = await readTextFile(target, budget);
    if (!imported) continue;
    seen.add(target);
    imports += 1;
    extra.push(`<!-- imported from ${rel} -->\n${imported}`);
  }
  return extra.length > 0 ? `${text}\n\n${extra.join("\n\n")}` : text;
}

async function readSources(
  kind: InstructionKind,
  paths: readonly string[],
  seen: Set<string>,
  budget: { remaining: number; limited: boolean },
): Promise<InstructionSource[]> {
  const sources: InstructionSource[] = [];
  for (const candidate of paths) {
    const path = canonicalPath(candidate);
    if (seen.has(path)) continue;
    const raw = await readTextFile(path, budget, kind !== "nested");
    if (raw === undefined) continue;
    seen.add(path);
    const text = await expandImports(path, raw, seen, budget);
    sources.push({ kind, path, text });
  }
  return sources;
}

async function readUnscopedProjectRules(
  cwd: string,
  seen: Set<string>,
  budget: { remaining: number; limited: boolean },
): Promise<InstructionSource[]> {
  const sources: InstructionSource[] = [];
  for (const segments of [
    [".flecten", "rules"],
    [".claude", "rules"],
  ] as const) {
    const dir = join(cwd, ...segments);
    let entries: string[];
    try {
      entries = (await readdir(dir)).filter((name) => name.endsWith(".md")).sort();
    } catch {
      continue;
    }
    for (const name of entries) {
      const candidate = canonicalPath(join(dir, name));
      if (seen.has(candidate)) continue;
      const raw = await readTextFile(candidate, budget);
      if (!raw) continue;
      const parsed = parseRuleFrontmatter(raw);
      // Path-scoped rules are injected lazily by `read` when matching files are accessed.
      if (parsed.paths.length > 0 || !parsed.body) continue;
      seen.add(candidate);
      sources.push({ kind: "project", path: candidate, text: parsed.body });
    }
  }
  return sources;
}

function limit(value: number | undefined, maximum: number): number {
  return value !== undefined && Number.isFinite(value)
    ? Math.max(0, Math.min(maximum, Math.floor(value)))
    : maximum;
}

function normalize(text: string): string {
  return oneLine(text);
}

function headingOf(line: string): string | undefined {
  const trimmed = line.trimStart();
  if (!trimmed.startsWith("#")) return undefined;
  let index = 0;
  while (trimmed[index] === "#") index += 1;
  const heading = trimmed.slice(index).trim();
  return heading.length > 0 ? heading : undefined;
}

function sections(text: string): Array<{ heading: string; body: string }> {
  const result: Array<{ heading: string; body: string }> = [];
  let heading: string | undefined;
  let body: string[] = [];
  let fenced = false;
  const flush = (): void => {
    if (heading === undefined) return;
    result.push({ heading, body: normalize(body.join("\n")) });
  };
  for (const line of text.split("\n")) {
    if (line.trimStart().startsWith("```")) {
      fenced = !fenced;
      if (heading !== undefined) body.push(line);
      continue;
    }
    const next = fenced ? undefined : headingOf(line);
    if (next !== undefined) {
      flush();
      heading = next;
      body = [];
      continue;
    }
    if (heading !== undefined) body.push(line);
  }
  flush();
  return result;
}

function conflictsOf(sources: readonly InstructionSource[]): InstructionConflict[] {
  const first = new Map<string, { path: string; body: string }>();
  const conflicts: InstructionConflict[] = [];
  const reported = new Set<string>();
  for (const source of sources) {
    for (const section of sections(source.text)) {
      const previous = first.get(section.heading);
      if (previous === undefined) {
        first.set(section.heading, { path: source.path, body: section.body });
        continue;
      }
      if (previous.path === source.path || previous.body === section.body) continue;
      if (reported.has(section.heading)) continue;
      reported.add(section.heading);
      conflicts.push({ heading: section.heading, paths: [previous.path, source.path] });
    }
  }
  return conflicts;
}

function render(sources: readonly InstructionSource[]): string {
  return sources
    .map((source) => {
      const scope =
        source.kind === "nested" ? `\nApplies to files under: ${dirname(source.path)}` : "";
      return `## ${source.kind} instructions\n\nSource: ${source.path}${scope}\n\n${source.text}`;
    })
    .join("\n\n");
}

export async function loadInstructions(
  cwd: string,
  locations: InstructionLocations = {},
): Promise<InstructionBundle> {
  const defaults = defaultInstructionLocations(cwd);
  const seen = new Set<string>();
  const sources: InstructionSource[] = [];
  const budget = { remaining: MAX_INSTRUCTION_BYTES, limited: false };

  for (const kind of ["managed", "user", "project", "local"] as const) {
    sources.push(...(await readSources(kind, locations[kind] ?? defaults[kind], seen, budget)));
  }
  if (locations.project === undefined) {
    sources.push(...(await readUnscopedProjectRules(cwd, seen, budget)));
  }

  if (locations.nested ?? defaults.nested) {
    const nested = await discoverNestedInstructions(
      cwd,
      limit(locations.nestedMaxDepth ?? defaults.nestedMaxDepth, 16),
      limit(locations.nestedMaxFiles ?? defaults.nestedMaxFiles, DEFAULT_NESTED_FILES),
    );
    budget.limited ||= nested.limited;
    sources.push(...(await readSources("nested", nested.paths, seen, budget)));
  }

  return {
    sources,
    text: [
      render(sources),
      ...(locations.nested === false ? [] : [instructionDiscovery.trim()]),
      ...(budget.limited ? [instructionLimit.trim()] : []),
    ]
      .filter(Boolean)
      .join("\n\n"),
    conflicts: conflictsOf(sources),
  };
}
