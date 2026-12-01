import { extname } from "node:path";
import type { DiagnosticItem } from "./types";

const SUBPROCESS_TIMEOUT_MS = 1_500;
const PYTHON_AST_SCRIPT =
  'import ast,json,sys\np=sys.argv[1]\ntry:\n ast.parse(open(p,"r",encoding="utf-8").read(),filename=p)\n print("[]")\nexcept SyntaxError as e:\n print(json.dumps([{"line":e.lineno or 1,"column":e.offset or 1,"code":"SyntaxError","message":e.msg or str(e)}]))\n';

const JS_TS_LOADERS: Readonly<Record<string, "ts" | "tsx" | "js" | "jsx">> = {
  ".ts": "ts",
  ".mts": "ts",
  ".cts": "ts",
  ".tsx": "tsx",
  ".js": "js",
  ".mjs": "js",
  ".cjs": "js",
  ".jsx": "jsx",
};

interface SpawnResult {
  exitCode: number | null;
  stdout: string;
  stderr: string;
  timedOut: boolean;
}

async function runBounded(
  cmd: string[],
  cwd: string,
  signal?: AbortSignal,
  timeoutMs = SUBPROCESS_TIMEOUT_MS,
): Promise<SpawnResult | undefined> {
  if (signal?.aborted) return undefined;
  let proc: ReturnType<typeof Bun.spawn>;
  try {
    proc = Bun.spawn({ cmd, cwd, stdout: "pipe", stderr: "pipe" });
  } catch {
    return undefined;
  }
  let timedOut = false;
  const kill = () => {
    try {
      proc.kill();
    } catch {}
  };
  const onAbort = () => kill();
  signal?.addEventListener("abort", onAbort, { once: true });
  const timer = setTimeout(() => {
    timedOut = true;
    kill();
  }, timeoutMs);
  try {
    const [stdout, stderr, exitCode] = await Promise.all([
      proc.stdout && typeof proc.stdout !== "number"
        ? new Response(proc.stdout).text()
        : Promise.resolve(""),
      proc.stderr && typeof proc.stderr !== "number"
        ? new Response(proc.stderr).text()
        : Promise.resolve(""),
      proc.exited,
    ]);
    return { exitCode, stdout, stderr, timedOut };
  } catch {
    return undefined;
  } finally {
    clearTimeout(timer);
    signal?.removeEventListener("abort", onAbort);
  }
}

function checkJson(file: string, content: string): DiagnosticItem[] {
  try {
    JSON.parse(content);
    return [];
  } catch (error) {
    const message = error instanceof Error ? error.message : String(error);
    return [{ file, line: 1, column: 1, code: "JSON", source: "json", message }];
  }
}

function checkJsTsSyntax(file: string, content: string, ext: string): DiagnosticItem[] {
  const loader = JS_TS_LOADERS[ext];
  if (!loader) return [];
  try {
    new Bun.Transpiler({ loader }).transformSync(content);
    return [];
  } catch (error) {
    const shaped = error as {
      message?: unknown;
      position?: { line?: unknown; column?: unknown };
    };
    const line = typeof shaped.position?.line === "number" ? shaped.position.line : 1;
    const column = typeof shaped.position?.column === "number" ? shaped.position.column + 1 : 1;
    const message =
      typeof shaped.message === "string" && shaped.message.trim().length > 0
        ? shaped.message.trim()
        : String(error);
    return [{ file, line, column, code: "SyntaxError", source: "bun", message }];
  }
}

async function checkPython(
  file: string,
  cwd: string,
  signal?: AbortSignal,
): Promise<DiagnosticItem[]> {
  const ruff = Bun.which("ruff");
  if (ruff) {
    const result = await runBounded(
      [ruff, "check", "--no-cache", "--output-format", "json", "--select", "E9,F63,F7,F82", file],
      cwd,
      signal,
    );
    if (result && !result.timedOut && result.stdout.trim().startsWith("[")) {
      try {
        const parsed = JSON.parse(result.stdout) as Array<{
          code?: unknown;
          message?: unknown;
          location?: { row?: unknown; column?: unknown };
        }>;
        return parsed.map((entry) => ({
          file,
          line: typeof entry.location?.row === "number" ? entry.location.row : 1,
          column: typeof entry.location?.column === "number" ? entry.location.column : 1,
          ...(typeof entry.code === "string" ? { code: entry.code } : {}),
          source: "ruff",
          message: typeof entry.message === "string" ? entry.message : "Python diagnostic",
        }));
      } catch {}
    }
  }
  const python = Bun.which("python3") ?? Bun.which("python");
  if (!python) return [];
  const result = await runBounded([python, "-c", PYTHON_AST_SCRIPT, file], cwd, signal);
  if (!result || result.timedOut || !result.stdout.trim().startsWith("[")) return [];
  try {
    const parsed = JSON.parse(result.stdout) as Array<{
      line?: unknown;
      column?: unknown;
      code?: unknown;
      message?: unknown;
    }>;
    return parsed.map((entry) => ({
      file,
      line: typeof entry.line === "number" ? entry.line : 1,
      column: typeof entry.column === "number" ? entry.column : 1,
      code: typeof entry.code === "string" ? entry.code : "SyntaxError",
      source: "python",
      message: typeof entry.message === "string" ? entry.message : "Syntax error",
    }));
  } catch {
    return [];
  }
}

function parseBashLineNumber(line: string): number {
  const marker = ": line ";
  const at = line.indexOf(marker);
  if (at < 0) return 1;
  let index = at + marker.length;
  let digits = "";
  while (index < line.length) {
    const ch = line[index] ?? "";
    if (ch >= "0" && ch <= "9") {
      digits += ch;
      index += 1;
    } else {
      break;
    }
  }
  const value = Number.parseInt(digits, 10);
  return Number.isFinite(value) && value > 0 ? value : 1;
}

async function checkBash(
  file: string,
  cwd: string,
  signal?: AbortSignal,
): Promise<DiagnosticItem[]> {
  const bash = Bun.which("bash");
  if (!bash) return [];
  const result = await runBounded([bash, "-n", file], cwd, signal);
  if (!result || result.timedOut || result.exitCode === 0) return [];
  const lines = result.stderr
    .split("\n")
    .map((entry) => entry.trim())
    .filter((entry) => entry.length > 0);
  return lines.slice(0, 6).map((text) => ({
    file,
    line: parseBashLineNumber(text),
    column: 1,
    code: "SyntaxError",
    source: "bash",
    message: text,
  }));
}

export async function runFastNativeCheck(
  file: string,
  content: string,
  cwd: string,
  signal?: AbortSignal,
): Promise<DiagnosticItem[]> {
  const ext = extname(file).toLowerCase();
  if (ext === ".json") return checkJson(file, content);
  if (ext in JS_TS_LOADERS) return checkJsTsSyntax(file, content, ext);
  if (ext === ".py") return checkPython(file, cwd, signal);
  if (ext === ".sh" || ext === ".bash") return checkBash(file, cwd, signal);
  return [];
}
