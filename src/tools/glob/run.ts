import type { Stats } from "node:fs";
import { readdir, stat } from "node:fs/promises";
import { join, sep } from "node:path";
import type { ToolResult } from "../../core/types";
import { withoutPrefix } from "../../util/text";
import { displayPath, resolveToolPath } from "../util/paths";
import { canReadSearchPath, type SearchContext } from "../util/read-permission";
import { readGitignore } from "./gitignore";
import type { GlobArgs } from "./schema";

const MAX_COLLECT = 2 * 1024 * 1024;
const IGNORED = [".git", ".flecten", ".liquid", ".flecten-migration", ".flecten-scratch", ".kilo"];
const GENERATED = [
  "node_modules",
  "dist",
  "release",
  "vendor",
  "build",
  "coverage",
  ".cache",
  "__pycache__",
  ".venv",
  "venv",
  "cache",
];

function ignored(path: string, args: GlobArgs): boolean {
  return path
    .split("/")
    .some(
      (segment) =>
        IGNORED.includes(segment) || (!args.includeGenerated && GENERATED.includes(segment)),
    );
}

function scanPattern(pattern: string): string {
  return pattern.includes("/") ? pattern : `**/${pattern}`;
}

async function collect(stream: ReadableStream<Uint8Array>): Promise<{
  text: string;
  capped: boolean;
}> {
  const decoder = new TextDecoder();
  let text = "";
  let bytes = 0;
  let capped = false;
  for await (const chunk of stream) {
    if (bytes + chunk.length > MAX_COLLECT) {
      capped = true;
      const slice = chunk.subarray(0, MAX_COLLECT - bytes);
      text += decoder.decode(slice, { stream: true });
      bytes = MAX_COLLECT;
      continue;
    }
    text += decoder.decode(chunk, { stream: true });
    bytes += chunk.length;
  }
  return { text: text + decoder.decode(), capped };
}

async function sortResults(args: GlobArgs, cwd: string, results: string[]): Promise<string[]> {
  if (args.mode === "entries" || args.sort === "path" || results.length <= 1) {
    return [...results].sort((a, b) => a.localeCompare(b));
  }
  const MAX_STAT = 1_500;
  if (results.length > MAX_STAT) {
    return [...results].sort((a, b) => a.localeCompare(b));
  }
  const timed = await Promise.all(
    results.map(async (rel) => {
      try {
        const info = await stat(resolveToolPath(cwd, rel));
        return { rel, mtime: info.mtimeMs };
      } catch {
        return { rel, mtime: 0 };
      }
    }),
  );
  timed.sort((a, b) => b.mtime - a.mtime || a.rel.localeCompare(b.rel));
  return timed.map((entry) => entry.rel);
}

async function finish(
  args: GlobArgs,
  cwd: string,
  rawResults: string[],
  limit: number,
  capped: boolean,
): Promise<ToolResult> {
  const results = await sortResults(args, cwd, rawResults);
  if (results.length === 0) {
    return {
      ok: true,
      output: "No files found matching pattern",
      data: {
        kind: "glob",
        pattern: args.pattern,
        mode: args.mode ?? "files",
        count: 0,
        offset: args.offset ?? 0,
        total: capped ? null : 0,
        totalAtLeast: 0,
        nextOffset: null,
        complete: !capped,
      },
    };
  }
  const total = results.length;
  const offset = args.offset ?? 0;
  const shown = results.slice(offset, offset + limit);
  const parts = [shown.join("\n")];
  if (total > offset + limit) {
    const noun = args.mode === "entries" ? "entries" : "files";
    parts.push(
      `[Showing ${shown.length} of ${capped ? "at least " : ""}${total} ${noun}. Use offset=${offset + shown.length} to continue, or narrow path/pattern.]`,
    );
  } else if (capped) {
    parts.push(`[File list capped at ${MAX_COLLECT} bytes; refine the pattern.]`);
  }
  return {
    ok: true,
    output: parts.join("\n\n"),
    data: {
      kind: "glob",
      pattern: args.pattern,
      mode: args.mode ?? "files",
      count: shown.length,
      offset,
      total: capped ? null : total,
      totalAtLeast: total,
      nextOffset: total > offset + shown.length ? offset + shown.length : null,
      complete: !capped,
    },
  };
}

async function entries(
  args: GlobArgs,
  context: SearchContext,
  searchPath: string,
): Promise<ToolResult> {
  const prefix = displayPath(context.cwd, searchPath);
  const matcher = await readGitignore(context.cwd);
  const pattern = new Bun.Glob(args.pattern);
  const results: string[] = [];
  for (const entry of await readdir(searchPath, { withFileTypes: true })) {
    if (context.signal.aborted) return { ok: false, output: "", error: "Glob aborted" };
    const relative = prefix === "." ? entry.name : `${prefix}/${entry.name}`;
    if (
      (!args.hidden && entry.name.startsWith(".")) ||
      ignored(entry.name, args) ||
      !pattern.match(entry.name)
    )
      continue;
    if (await matcher(relative)) continue;
    if (!(await canReadSearchPath(context, join(searchPath, entry.name), "glob"))) continue;
    results.push(`${relative}${entry.isDirectory() ? "/" : ""}`);
  }
  return finish(args, context.cwd, results, args.maxResults ?? 500, false);
}

async function validateDirectory(path: string, label: string): Promise<string | undefined> {
  let info: Stats;
  try {
    info = await stat(path);
  } catch {
    return `Path not found: ${label}`;
  }
  if (!info.isDirectory()) return `${label} is a file; glob searches directories`;
  return undefined;
}

export async function runGlobFallback(args: GlobArgs, context: SearchContext): Promise<ToolResult> {
  const searchPath = resolveToolPath(context.cwd, args.path ?? ".");
  const problem = await validateDirectory(searchPath, args.path ?? ".");
  if (problem) return { ok: false, output: "", error: problem };
  if (args.mode === "entries") return entries(args, context, searchPath);

  const limit = args.maxResults ?? 500;
  const prefix = displayPath(context.cwd, searchPath);
  const matcher = await readGitignore(context.cwd);
  const glob = new Bun.Glob(scanPattern(args.pattern));
  const results: string[] = [];

  for await (const nativePath of glob.scan({
    cwd: searchPath,
    onlyFiles: true,
    dot: args.hidden === true,
  })) {
    const relative = nativePath.split(sep).join("/");
    if (context.signal.aborted) {
      return { ok: false, output: "", error: "Glob aborted" };
    }
    if (
      ignored(relative, args) ||
      (await matcher(prefix === "." ? relative : `${prefix}/${relative}`))
    )
      continue;
    if (!(await canReadSearchPath(context, join(searchPath, relative), "glob"))) continue;
    results.push(prefix === "." ? relative : `${prefix}/${relative}`);
  }

  return finish(args, context.cwd, results, limit, false);
}

export async function runGlob(args: GlobArgs, context: SearchContext): Promise<ToolResult> {
  const searchPath = resolveToolPath(context.cwd, args.path ?? ".");
  const problem = await validateDirectory(searchPath, args.path ?? ".");
  if (problem) return { ok: false, output: "", error: problem };
  if (args.mode === "entries") return entries(args, context, searchPath);

  const rg = Bun.which("rg");
  if (!rg) return runGlobFallback(args, context);

  const limit = args.maxResults ?? 500;
  const prefix = displayPath(context.cwd, searchPath);
  const command = [
    rg,
    "--files",
    "--no-config",
    "--no-require-git",
    "--sort=path",
    "--path-separator=/",
  ];
  if (args.hidden) command.push("--hidden");
  for (const directory of IGNORED) command.push("--glob", `!**/${directory}/**`);
  command.push("--glob", "!**/secrets.json");
  command.push("--glob", "!**/.env");
  command.push("--glob", "!**/.env.*");
  if (!args.includeGenerated)
    for (const directory of GENERATED) command.push("--glob", `!**/${directory}/**`);
  command.push(".");
  const proc = Bun.spawn({
    cmd: command,
    cwd: searchPath,
    stdout: "pipe",
    stderr: "pipe",
  });
  const abort = () => proc.kill("SIGKILL");
  if (context.signal.aborted) abort();
  else context.signal.addEventListener("abort", abort, { once: true });

  const [stdout, stderr, exitCode] = await Promise.all([
    collect(proc.stdout),
    collect(proc.stderr),
    proc.exited,
  ]);
  context.signal.removeEventListener("abort", abort);
  if (context.signal.aborted) return { ok: false, output: "", error: "Glob aborted" };
  if (exitCode !== 0 && exitCode !== 1) {
    return {
      ok: false,
      output: "",
      error: stderr.text.trim() || `ripgrep exited with code ${exitCode}`,
    };
  }

  const results: string[] = [];
  const filter = new Bun.Glob(scanPattern(args.pattern));
  const completeLines = stdout.capped
    ? stdout.text.slice(0, stdout.text.lastIndexOf("\n"))
    : stdout.text;
  const verify = Boolean(context.permissions || context.sandbox);
  for (const rawLine of completeLines.split("\n")) {
    const line = rawLine.endsWith("\r") ? rawLine.slice(0, -1) : rawLine;
    if (!line) continue;
    const clean = withoutPrefix(line.replaceAll("\\", "/"), "./");
    if (ignored(clean, args) || !filter.match(clean)) continue;
    if (verify && !(await canReadSearchPath(context, join(searchPath, clean), "glob"))) continue;
    results.push(prefix === "." ? clean : `${prefix}/${clean}`);
  }
  return finish(args, context.cwd, results, limit, stdout.capped);
}
