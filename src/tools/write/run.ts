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
import { mutationPath } from "../util/mutation-path";
import { displayPath } from "../util/paths";
import type { WriteArgs } from "./schema";

export async function runWrite(
  args: WriteArgs,
  context: {
    cwd: string;
    authorizedExternalPaths?: string[];
    signal?: AbortSignal;
    sessionId?: string;
    sandbox?: SandboxPolicy | undefined;
    reads: {
      record(path: string, content: string): void;
      verify?(path: string, content: string): "ok" | "unread" | "changed";
    };
    diagnostics?: FileDiagnostics | undefined;
    checkpoints?: CheckpointStore;
  },
): Promise<ToolResult> {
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

  let previous = "";
  let existed = false;
  let mode: number | undefined;
  let encoding: Encoding = "utf-8";
  let bomBytes = 0;
  try {
    const info = await stat(path);
    if (info.isDirectory()) {
      return { ok: false, output: "", error: `${args.path} is a directory` };
    }
    if (!info.isFile()) {
      return { ok: false, output: "", error: `${args.path} is not a regular file` };
    }
    mode = info.mode & 0o777;
    const decoded = decodeFileBytes(new Uint8Array(await Bun.file(path).arrayBuffer()));
    previous = decoded.text;
    encoding = decoded.encoding;
    bomBytes = decoded.bomBytes;
    existed = true;
  } catch (error) {
    if ((error as NodeJS.ErrnoException).code !== "ENOENT") {
      return {
        ok: false,
        output: "",
        error: `Cannot read ${args.path} before writing: ${error instanceof Error ? error.message : String(error)}`,
      };
    }
  }

  if (existed && context.reads.verify) {
    const state = context.reads.verify(path, previous);
    if (state === "unread") {
      return {
        ok: false,
        output: "",
        error: `Read ${args.path} before overwriting it. This protects the file from an accidental clobber.`,
      };
    }
    if (state === "changed") {
      return {
        ok: false,
        output: "",
        error: `${args.path} changed since it was read. Read it again before overwriting.${await changedBy(context, path, displayPath(context.cwd, path))}`,
      };
    }
  }

  const display = displayPath(context.cwd, path);
  const beforeDiag: DiagnosticSnapshot =
    existed && context.diagnostics
      ? await context.diagnostics.beforeWrite([path], context.signal)
      : new Map();
  let checkpointId: string | undefined;
  let checkpointNote = "";
  if (context.checkpoints) {
    try {
      const checkpoint = await context.checkpoints.capture({
        ...(context.signal ? { signal: context.signal } : {}),
        paths: [display],
        label: `write ${display}`,
        tool: "write",
        ...(context.sessionId ? { sessionId: context.sessionId } : {}),
        preImages: { [display]: existed ? { content: previous } : null },
      });
      checkpointId = checkpoint.id;
    } catch (error) {
      checkpointNote = `\nCheckpoint skipped: ${error instanceof Error ? error.message : String(error)}`;
    }
  }

  const content =
    existed && previous.includes("\r\n") && !args.content.includes("\r\n")
      ? args.content.replaceAll("\n", "\r\n")
      : args.content;
  try {
    const payload = existed ? encodeFileText(content, encoding, bomBytes) : content;
    await atomicWrite(path, payload, mode, context.signal);
  } catch (error) {
    return {
      ok: false,
      output: "",
      error: `Cannot write ${args.path}: ${error instanceof Error ? error.message : String(error)}`,
    };
  }
  const recorded =
    existed && encoding === "utf-8" && bomBytes === 3 && !content.startsWith("\uFEFF")
      ? `\uFEFF${content}`
      : content;
  context.reads.record(path, recorded);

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
  const diff = diffText(previous, args.content);
  const baseOutput = `Wrote ${display} (${Buffer.byteLength(args.content, "utf8")} bytes, +${diff.add} -${diff.del}).${checkpointNote}`;
  const notes = await postWriteNotes(
    [{ path, before: existed ? previous : null, after: content }],
    context,
    delta.length > 0,
  );
  return {
    ok: true,
    output: [baseOutput, diagText, notes].filter((part) => part.length > 0).join("\n\n"),
    data: {
      kind: "file",
      path: display,
      state: existed ? "M" : "A",
      add: diff.add,
      del: diff.del,
      hunks: diff.hunks,
      ...(checkpointId ? { checkpointId } : {}),
      ...(delta.length > 0 ? { diagnostics: delta } : {}),
    },
  };
}
