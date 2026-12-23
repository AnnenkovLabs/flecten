import { stat } from "node:fs/promises";
import type { ToolResult } from "../../core/types";
import { atomicWrite } from "../../util/atomic";
import { defineTool, type ToolContext } from "../types";
import { diffText } from "../util/diff";
import { mutationPath } from "../util/mutation-path";
import { displayPath } from "../util/paths";
import { changeNotebook } from "./cells";
import { type NotebookEditArgs, notebookEditSpec } from "./schema";

const failed = (error: string): ToolResult => ({ ok: false, output: "", error });
const message = (error: unknown) => (error instanceof Error ? error.message : String(error));

export async function runNotebookEdit(
  args: NotebookEditArgs,
  context: ToolContext,
): Promise<ToolResult> {
  try {
    const path = await mutationPath(
      context.cwd,
      args.path,
      undefined,
      context.authorizedExternalPaths,
    );
    if (!path.toLowerCase().endsWith(".ipynb"))
      return failed(`${args.path} is not a .ipynb file. Use edit for it.`);
    const decision = await context.sandbox?.checkWrite(path);
    if (decision && !decision.allowed) return failed(decision.reason);
    const info = await stat(path);
    // The same decoding as `read`, which recorded what it saw. Notebooks are UTF-8 by format.
    const raw = await Bun.file(path).text();
    const check = context.reads.verify(path, raw);
    if (check === "unread")
      return failed(`Read ${args.path} before editing it. The file must be read in this session.`);
    if (check === "changed")
      return failed(`${args.path} changed after it was read. Read it again before editing.`);
    const { text, summary } = changeNotebook(raw, args);
    const display = displayPath(context.cwd, path);

    let checkpointId: string | undefined;
    let note = "";
    if (context.checkpoints) {
      try {
        const checkpoint = await context.checkpoints.capture({
          signal: context.signal,
          paths: [display],
          label: `notebook_edit ${display}`,
          tool: "notebook_edit",
          sessionId: context.sessionId,
          preImages: { [display]: { content: raw } },
        });
        checkpointId = checkpoint.id;
      } catch (error) {
        note = `\nCheckpoint skipped: ${message(error)}`;
      }
    }
    await atomicWrite(path, text, info.mode & 0o777, context.signal);
    context.reads.record(path, text);
    if (checkpointId) {
      await context.checkpoints?.recordAfter(checkpointId).catch((error: unknown) => {
        note += `\nCheckpoint incomplete: ${message(error)}`;
      });
    }
    const diff = diffText(raw, text);
    return {
      ok: true,
      output: `${display}: ${summary}${note}`,
      data: {
        kind: "file",
        path: display,
        state: "M",
        add: diff.add,
        del: diff.del,
        hunks: diff.hunks,
        ...(checkpointId ? { checkpointId } : {}),
      },
    };
  } catch (error) {
    return failed(message(error));
  }
}

export const notebookEditTool = defineTool<NotebookEditArgs>({
  ...notebookEditSpec,
  mutating: true,
  loading: "rare",
  permission: () => "write",
  execute: runNotebookEdit,
});
