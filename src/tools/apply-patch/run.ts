import { randomUUID } from "node:crypto";
import { lstat, mkdir, open, rm } from "node:fs/promises";
import { basename, dirname, join } from "node:path";
import type { ToolResult } from "../../core/types";
import { renameWithRetry } from "../../util/atomic";
import { postWriteNotes } from "../diagnostics/post-write";
import { type DiagnosticSnapshot, formatDiagnosticDelta } from "../diagnostics/types";
import { defineTool, type ToolContext } from "../types";
import { type DiffHunk, diffText } from "../util/diff";
import { decodeFileBytes, type Encoding, encodeFileText } from "../util/encoding";
import { mutationPath } from "../util/mutation-path";
import { displayPath } from "../util/paths";
import { applyHunks } from "./hunks";
import { type PatchFile, parseApplyPatch } from "./parse";
import { type ApplyPatchArgs, applyPatchSpec } from "./schema";

interface FileChange {
  path: string;
  display: string;
  previous: string | null;
  content: string | null;
  encoding: Encoding;
  bomBytes: number;
}

interface ChangeSummary {
  path: string;
  from?: string;
  state: "A" | "M" | "D" | "R";
  add: number;
  del: number;
  hunks: DiffHunk[];
}

function message(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

function failure(error: unknown): ToolResult {
  return { ok: false, output: "", error: message(error) };
}

function isMissing(error: unknown): boolean {
  return (error as NodeJS.ErrnoException).code === "ENOENT";
}

async function checkSandbox(context: ToolContext, path: string): Promise<void> {
  if (context.sandbox === undefined) return;
  const decision = await context.sandbox.checkWrite(path);
  if (!decision.allowed) throw new Error(decision.reason);
}

async function readExisting(
  path: string,
  input: string,
): Promise<{ text: string; encoding: Encoding; bomBytes: number } | null> {
  const info = await lstat(path).catch((error: unknown) => {
    if (isMissing(error)) return undefined;
    throw error;
  });
  if (info === undefined) return null;
  if (info.isDirectory()) throw new Error(`${input} is a directory`);
  if (!info.isFile() && !info.isSymbolicLink()) {
    throw new Error(`${input} is not a regular file`);
  }
  const decoded = decodeFileBytes(new Uint8Array(await Bun.file(path).arrayBuffer()));
  return { text: decoded.text, encoding: decoded.encoding, bomBytes: decoded.bomBytes };
}

async function stageFile(
  path: string,
  content: string,
  encoding: Encoding,
  bomBytes: number,
): Promise<string> {
  await mkdir(dirname(path), { recursive: true });
  const temp = join(dirname(path), `.${basename(path)}.${randomUUID()}.flecten-tmp`);
  const info = await lstat(path).catch(() => undefined);
  const mode = info?.isFile() ? info.mode & 0o777 : undefined;
  const payload = encodeFileText(content, encoding, bomBytes);
  const handle = await open(temp, "wx", mode);
  try {
    await handle.writeFile(payload);
    await handle.sync();
  } finally {
    await handle.close();
  }
  return temp;
}

const caseInsensitiveFs = process.platform === "win32" || process.platform === "darwin";
const pathKey = (path: string) => (caseInsensitiveFs ? path.toLowerCase() : path);

async function commitChanges(changes: FileChange[], signal: AbortSignal): Promise<void> {
  signal.throwIfAborted();
  const staged: Array<{ path: string; temp: string }> = [];
  const rollbackTemps: string[] = [];
  let published = false;
  try {
    for (const change of changes) {
      if (change.content !== null)
        staged.push({
          path: change.path,
          temp: await stageFile(change.path, change.content, change.encoding, change.bomBytes),
        });
    }
    signal.throwIfAborted();
    published = true;
    const retry = process.platform === "win32" ? { maxRetries: 5, retryDelay: 50 } : undefined;
    const stagedKeys = new Set(staged.map((entry) => pathKey(entry.path)));
    const removals = changes.filter((change) => change.content === null);
    for (const change of removals) {
      if (stagedKeys.has(pathKey(change.path))) await rm(change.path, retry);
    }
    for (const entry of staged) await renameWithRetry(entry.temp, entry.path, signal);
    for (const change of removals) {
      if (!stagedKeys.has(pathKey(change.path))) await rm(change.path, retry);
    }
  } catch (error) {
    await Promise.all(
      staged.map((entry) => rm(entry.temp, { force: true }).catch(() => undefined)),
    );
    for (const change of published ? changes : []) {
      try {
        if (change.previous === null) await rm(change.path, { force: true });
        else {
          const temp = await stageFile(
            change.path,
            change.previous,
            change.encoding,
            change.bomBytes,
          );
          rollbackTemps.push(temp);
          await renameWithRetry(temp, change.path);
        }
      } catch {}
    }
    await Promise.all(
      rollbackTemps.map((temp) => rm(temp, { force: true }).catch(() => undefined)),
    );
    throw error;
  }
}

function summarize(
  previous: string,
  content: string,
): Pick<ChangeSummary, "add" | "del" | "hunks"> {
  const diff = diffText(previous, content);
  return { add: diff.add, del: diff.del, hunks: diff.hunks };
}

export async function runApplyPatch(
  args: ApplyPatchArgs,
  context: ToolContext,
): Promise<ToolResult> {
  let files: PatchFile[];
  try {
    files = parseApplyPatch(args.patch);
  } catch (error) {
    return failure(error);
  }

  const changes: FileChange[] = [];
  const summaries: ChangeSummary[] = [];
  const seen = new Set<string>();

  try {
    context.signal.throwIfAborted();
    const resolved = new Map<PatchFile, string>();
    for (const file of files) {
      const path = await mutationPath(
        context.cwd,
        file.path,
        args.why,
        context.authorizedExternalPaths,
      );
      await checkSandbox(context, path);
      if (seen.has(pathKey(path))) throw new Error(`Patch changes ${file.path} more than once`);
      seen.add(pathKey(path));
      resolved.set(file, path);
    }

    for (const file of files) {
      const path = resolved.get(file);
      if (path === undefined) throw new Error(`Could not resolve ${file.path}`);
      const display = displayPath(context.cwd, path);
      const existing = await readExisting(path, file.path);
      const previous = existing?.text ?? null;
      const encoding: Encoding = existing?.encoding ?? "utf-8";
      const bomBytes = existing?.bomBytes ?? 0;

      if (file.kind === "add") {
        if (previous !== null) throw new Error(`Add File: ${file.path} already exists`);
        const content = file.content.length > 0 ? `${file.content.join("\n")}\n` : "";
        changes.push({ path, display, previous: null, content, encoding: "utf-8", bomBytes: 0 });
        summaries.push({ path: display, state: "A", ...summarize("", content) });
        continue;
      }

      if (file.kind === "delete") {
        if (previous === null) throw new Error(`Delete File: ${file.path} not found`);
        const readState = context.reads.verify(path, previous);
        if (readState === "unread") {
          throw new Error(`Read ${file.path} before deleting it via apply_patch.`);
        }
        if (readState === "changed") {
          throw new Error(`${file.path} changed after it was read. Read it again before patching.`);
        }
        changes.push({ path, display, previous, content: null, encoding, bomBytes });
        summaries.push({ path: display, state: "D", ...summarize(previous, "") });
        continue;
      }

      if (previous === null) throw new Error(`Update File: ${file.path} not found`);
      const readState = context.reads.verify(path, previous);
      if (readState === "unread") {
        throw new Error(
          `Read ${file.path} before patching it. The file must be read in this session.`,
        );
      }
      if (readState === "changed") {
        throw new Error(`${file.path} changed after it was read. Read it again before patching.`);
      }
      const hasBom = previous.startsWith("\uFEFF");
      const body = hasBom ? previous.slice(1) : previous;
      const nextBody = file.hunks.length === 0 ? body : applyHunks(file.path, body, file.hunks);
      const content = hasBom ? `\uFEFF${nextBody}` : nextBody;

      if (file.moveTo === undefined) {
        changes.push({ path, display, previous, content, encoding, bomBytes });
        summaries.push({ path: display, state: "M", ...summarize(previous, content) });
        continue;
      }

      const targetPath = await mutationPath(
        context.cwd,
        file.moveTo,
        args.why,
        context.authorizedExternalPaths,
      );
      await checkSandbox(context, targetPath);
      const caseOnlyMove =
        caseInsensitiveFs && pathKey(targetPath) === pathKey(path) && targetPath !== path;
      if (!caseOnlyMove && seen.has(pathKey(targetPath)))
        throw new Error(`Patch moves to ${file.moveTo} more than once`);
      seen.add(pathKey(targetPath));
      const targetPrevious = caseOnlyMove ? null : await readExisting(targetPath, file.moveTo);
      if (targetPrevious !== null) throw new Error(`Move to: ${file.moveTo} already exists`);

      changes.push({ path, display, previous, content: null, encoding, bomBytes });
      changes.push({
        path: targetPath,
        display: displayPath(context.cwd, targetPath),
        previous: null,
        content,
        encoding,
        bomBytes,
      });
      summaries.push({
        path: displayPath(context.cwd, targetPath),
        from: display,
        state: "R",
        ...summarize(previous, content),
      });
    }
  } catch (error) {
    return failure(error);
  }

  const existingTargets = changes
    .filter((change) => change.previous !== null && change.content !== null)
    .map((change) => change.path);
  const writtenTargets = changes
    .filter((change) => change.content !== null)
    .map((change) => change.path);
  const beforeDiag: DiagnosticSnapshot = context.diagnostics
    ? await context.diagnostics.beforeWrite(existingTargets, context.signal)
    : new Map();

  const displays = changes.map((change) => change.display);
  let checkpointId: string | undefined;
  let checkpointNote = "";
  if (context.checkpoints) {
    try {
      const preImages: Record<string, { content: string } | null> = {};
      for (const change of changes) {
        preImages[change.display] = change.previous === null ? null : { content: change.previous };
      }
      const checkpoint = await context.checkpoints.capture({
        signal: context.signal,
        paths: displays,
        label: `apply_patch ${files.length} file(s)`,
        tool: "apply_patch",
        sessionId: context.sessionId,
        preImages,
      });
      checkpointId = checkpoint.id;
    } catch (error) {
      checkpointNote = `\nCheckpoint skipped: ${message(error)}`;
    }
  }

  try {
    await commitChanges(changes, context.signal);
  } catch (error) {
    return failure(error);
  }

  for (const change of changes) {
    if (change.content === null) context.reads.forget(change.path);
    else context.reads.record(change.path, change.content);
  }

  if (checkpointId && context.checkpoints) {
    try {
      await context.checkpoints.recordAfter(checkpointId);
    } catch (error) {
      checkpointNote += `\nCheckpoint incomplete: ${message(error)}`;
    }
  }

  const delta = context.diagnostics
    ? await context.diagnostics.afterWrite(writtenTargets, beforeDiag, context.signal)
    : [];
  const diagText = formatDiagnosticDelta(context.cwd, delta);

  const add = summaries.reduce((total, file) => total + file.add, 0);
  const del = summaries.reduce((total, file) => total + file.del, 0);
  const lines = summaries.map((file) => {
    const label = file.from === undefined ? file.path : `${file.from} -> ${file.path}`;
    return `${file.state} ${label} (+${file.add} -${file.del})`;
  });
  const baseOutput = [
    `Applied patch to ${summaries.length} file(s) (+${add} -${del})`,
    ...lines,
  ].join("\n");
  const notes = await postWriteNotes(
    changes.map((change) => ({
      path: change.path,
      before: change.previous,
      after: change.content,
    })),
    context,
    delta.length > 0,
  );
  const output = [`${baseOutput}${checkpointNote}`, diagText, notes]
    .filter((part) => part.length > 0)
    .join("\n\n");

  return {
    ok: true,
    output,
    data: {
      kind: "patch",
      files: summaries,
      add,
      del,
      ...(checkpointId ? { checkpointId } : {}),
      ...(delta.length > 0 ? { diagnostics: delta } : {}),
    },
  };
}

export const applyPatchTool = defineTool({
  ...applyPatchSpec,
  mutating: true,
  execute: runApplyPatch,
});
