import { stat } from "node:fs/promises";
import type { ToolResult } from "../../core/types";
import type { SandboxPolicy } from "../../security/sandbox";
import type { CheckpointStore } from "../../store/checkpoints";
import { atomicWrite } from "../../util/atomic";
import { postWriteNotes } from "../diagnostics/post-write";
import {
  type DiagnosticSnapshot,
  type FileDiagnostics,
  formatDiagnosticDelta,
} from "../diagnostics/types";
import { changedBy } from "../util/changed-by";
import { diffText } from "../util/diff";
import { decodeFileBytes, type Encoding, encodeFileText } from "../util/encoding";
import { applyHashEdits } from "../util/hashline";
import { mutationPath } from "../util/mutation-path";
import { displayPath } from "../util/paths";
import type { ReadTracker } from "../util/read-tracker";
import {
  findEditMatches,
  lineNumberAt,
  type Match,
  type MatchStrategy,
  mismatchHint,
  normalizeEndings,
  splitBom,
  withEndings,
} from "./match";
import type { EditArgs, HashEditItem } from "./schema";

interface Hunk {
  oldString: string;
  newString: string;
  replaceAll: boolean;
}

interface Selected extends Match {
  newString: string;
  hunk: number;
}

interface Planned {
  body: string;
  count: number;
  label: string;
}

/** Labels in priority order; anchored fuzzy matches also name the replaced lines to check. */
const STRATEGY_LABELS: ReadonlyArray<readonly [MatchStrategy, string]> = [
  ["indent", "indentation aligned"],
  ["trimEnd", "trailing whitespace normalized"],
  ["unicode", "punctuation normalized"],
  ["whitespace", "whitespace normalized"],
  ["escape", "escapes normalized"],
  ["trimmedBoundary", "blank boundary lines ignored"],
  ["blockAnchor", "matched by first and last line"],
  ["contextAware", "matched by surrounding lines"],
];
const ANCHORED = new Set<MatchStrategy>(["blockAnchor", "contextAware"]);

function collectHunks(args: EditArgs): Hunk[] | string {
  if (args.hashEdits) return [];
  if (args.edits) {
    if (args.oldString !== undefined || args.newString !== undefined) {
      return "Pass either oldString/newString or edits, not both";
    }
    return args.edits.map((hunk) => ({
      oldString: hunk.oldString,
      newString: hunk.newString,
      replaceAll: hunk.replaceAll === true,
    }));
  }
  if (args.oldString === undefined || args.newString === undefined) {
    return "oldString and newString are required when edits is not provided";
  }
  return [
    { oldString: args.oldString, newString: args.newString, replaceAll: args.replaceAll === true },
  ];
}

function strategyLabel(
  strategies: ReadonlySet<MatchStrategy>,
  anchored: readonly string[],
): string {
  const label = STRATEGY_LABELS.find(([strategy]) => strategies.has(strategy))?.[1];
  const parts = [
    ...(label ? [label] : []),
    ...(anchored.length > 0 ? [`replaced lines ${anchored.join(", ")}, check them`] : []),
  ];
  return parts.length > 0 ? ` (${parts.join("; ")})` : "";
}

function planHashEdits(body: string, edits: readonly HashEditItem[]): Planned | string {
  const result = applyHashEdits(body, edits);
  return result.ok
    ? { body: result.body, count: result.applied, label: " (hashline)" }
    : result.error;
}

function planReplacements(body: string, hunks: readonly Hunk[]): Planned | string {
  const selected: Selected[] = [];
  const strategies = new Set<MatchStrategy>();
  const anchored: string[] = [];
  for (const [index, hunk] of hunks.entries()) {
    const label = hunks.length > 1 ? `Hunk ${index + 1}: ` : "";
    const oldString = normalizeEndings(hunk.oldString);
    const newString = normalizeEndings(hunk.newString);
    if (oldString === newString) return `${label}oldString and newString are identical`;
    if (oldString.length === 0)
      return `${label}oldString must not be empty; use write for a new file`;
    const found = findEditMatches(body, oldString, newString, hunk.replaceAll);
    const matches = found.matches;
    if (matches.length === 0) {
      return `${label}Could not find oldString in the file. It must match exactly, including whitespace and surrounding context.${mismatchHint(body, oldString, newString)}`;
    }
    if (matches.length > 1 && !hunk.replaceAll) {
      const sampleLines = matches
        .slice(0, 5)
        .map((match) => lineNumberAt(body, match.start))
        .join(", ");
      const suffix = matches.length > 5 ? ", ..." : "";
      return `${label}oldString matches ${matches.length} places (lines ${sampleLines}${suffix}). Add surrounding context or set replaceAll to true.`;
    }
    strategies.add(found.strategy);
    const chosen = hunk.replaceAll ? matches : matches.slice(0, 1);
    for (const match of chosen) {
      if (ANCHORED.has(found.strategy)) {
        const last = lineNumberAt(body, Math.max(match.start, match.end - 1));
        anchored.push(`${lineNumberAt(body, match.start)}-${last}`);
      }
      const replacement = withEndings(
        body.slice(match.start, match.end),
        found.newString,
        match.ending,
      );
      if (replacement === undefined) {
        return `${label}Mixed line-ending region is too large to align safely; use smaller exact edits.`;
      }
      selected.push({ ...match, newString: replacement, hunk: index });
    }
  }
  selected.sort((left, right) => left.start - right.start);
  for (let index = 1; index < selected.length; index += 1) {
    const previous = selected[index - 1];
    const current = selected[index];
    if (previous && current && current.start < previous.end) {
      return `Hunk ${current.hunk + 1} overlaps hunk ${previous.hunk + 1}; combine them into one edit.`;
    }
  }
  let finalBody = "";
  let cursor = 0;
  for (const match of selected) {
    finalBody += body.slice(cursor, match.start);
    finalBody += match.newString;
    cursor = match.end;
  }
  finalBody += body.slice(cursor);
  return { body: finalBody, count: selected.length, label: strategyLabel(strategies, anchored) };
}

export async function runEdit(
  args: EditArgs,
  context: {
    cwd: string;
    authorizedExternalPaths?: string[];
    signal?: AbortSignal;
    sessionId?: string;
    sandbox?: SandboxPolicy | undefined;
    reads: ReadTracker;
    diagnostics?: FileDiagnostics | undefined;
    checkpoints?: CheckpointStore;
  },
): Promise<ToolResult> {
  const hunks = collectHunks(args);
  if (typeof hunks === "string") {
    return { ok: false, output: "", error: hunks };
  }
  if (hunks.length === 0 && !args.hashEdits) {
    return { ok: false, output: "", error: "edits must contain at least one hunk" };
  }

  let path: string;
  try {
    path = await mutationPath(context.cwd, args.path, args.why, context.authorizedExternalPaths);
    if (context.sandbox) {
      const decision = await context.sandbox.checkWrite(path);
      if (!decision.allowed) return { ok: false, output: "", error: decision.reason };
    }
  } catch (error) {
    return { ok: false, output: "", error: error instanceof Error ? error.message : String(error) };
  }

  let raw: string;
  let mode: number | undefined;
  let encoding: Encoding = "utf-8";
  let bomBytes = 0;
  try {
    const info = await stat(path);
    if (!info.isFile()) {
      return { ok: false, output: "", error: `${args.path} is not a regular file` };
    }
    mode = info.mode & 0o777;
    const decoded = decodeFileBytes(new Uint8Array(await Bun.file(path).arrayBuffer()));
    raw = decoded.text;
    encoding = decoded.encoding;
    bomBytes = decoded.bomBytes;
  } catch (error) {
    const missing = (error as NodeJS.ErrnoException).code === "ENOENT";
    return {
      ok: false,
      output: "",
      error: missing
        ? `File not found: ${args.path}`
        : `Cannot read ${args.path}: ${error instanceof Error ? error.message : String(error)}`,
    };
  }

  const check = context.reads.verify(path, raw);
  if (check === "unread") {
    return {
      ok: false,
      output: "",
      error: `Read ${args.path} before editing it. The file must be read in this session.`,
    };
  }
  if (check === "changed") {
    return {
      ok: false,
      output: "",
      error: `${args.path} changed after it was read. Read it again before editing.${await changedBy(context, path, displayPath(context.cwd, path))}`,
    };
  }

  const { bom, body } = splitBom(raw);
  const planned = args.hashEdits
    ? planHashEdits(body, args.hashEdits)
    : planReplacements(body, hunks);
  if (typeof planned === "string") return { ok: false, output: "", error: planned };
  const finalBody = planned.body;
  if (finalBody === body) {
    return { ok: false, output: "", error: "The edit leaves the file unchanged" };
  }

  const final = bom ? `\uFEFF${finalBody}` : finalBody;
  const display = displayPath(context.cwd, path);
  const beforeDiag: DiagnosticSnapshot = context.diagnostics
    ? await context.diagnostics.beforeWrite([path], context.signal)
    : new Map();

  let checkpointId: string | undefined;
  let checkpointNote = "";
  if (context.checkpoints) {
    try {
      const checkpoint = await context.checkpoints.capture({
        ...(context.signal ? { signal: context.signal } : {}),
        paths: [display],
        label: `edit ${display}`,
        tool: "edit",
        ...(context.sessionId ? { sessionId: context.sessionId } : {}),
        preImages: { [display]: { content: raw } },
      });
      checkpointId = checkpoint.id;
    } catch (error) {
      checkpointNote = `\nCheckpoint skipped: ${error instanceof Error ? error.message : String(error)}`;
    }
  }

  try {
    await atomicWrite(path, encodeFileText(final, encoding, bomBytes), mode, context.signal);
  } catch (error) {
    return {
      ok: false,
      output: "",
      error: `Cannot write ${args.path}: ${error instanceof Error ? error.message : String(error)}`,
    };
  }
  context.reads.record(path, final);

  if (checkpointId && context.checkpoints) {
    try {
      await context.checkpoints.recordAfter(checkpointId);
    } catch (error) {
      checkpointNote += `\nCheckpoint incomplete: ${error instanceof Error ? error.message : String(error)}`;
    }
  }

  const delta = context.diagnostics
    ? await context.diagnostics.afterWrite([path], beforeDiag, context.signal)
    : [];
  const diagText = formatDiagnosticDelta(context.cwd, delta);

  const diff = diffText(body, finalBody);
  const unit = args.hashEdits ? "hashline edit(s)" : "replacement(s)";
  const baseOutput = `Edited ${display}: ${planned.count} ${unit}${planned.label}, +${diff.add} -${diff.del}.${checkpointNote}`;
  const notes = await postWriteNotes(
    [{ path, before: body, after: finalBody }],
    context,
    delta.length > 0,
  );
  return {
    ok: true,
    output: [baseOutput, diagText, notes].filter((part) => part.length > 0).join("\n\n"),
    data: {
      kind: "file",
      path: display,
      state: "M",
      add: diff.add,
      del: diff.del,
      hunks: diff.hunks,
      ...(checkpointId ? { checkpointId } : {}),
      ...(delta.length > 0 ? { diagnostics: delta } : {}),
    },
  };
}
