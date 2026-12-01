import { isJsTsFile, syntaxErrorsForJsTs } from "../util/ast-symbols";
import { displayPath } from "../util/paths";
import { computeRippleChecklist } from "./ripple";
import type { FileDiagnostics } from "./types";

/** One file a mutating tool wrote; `null` means the file did not exist before or was deleted. */
export interface WrittenFile {
  readonly path: string;
  readonly before: string | null;
  readonly after: string | null;
}

export interface PostWriteContext {
  readonly cwd: string;
  readonly diagnostics?: FileDiagnostics | undefined;
  /** Session read tracker; callers already read are left out of the checklist. */
  readonly reads?: object | undefined;
  readonly signal?: AbortSignal | undefined;
}

const MAX_PARSE_CHARS = 512_000;
const MAX_RIPPLE_FILES = 3;

/** Parse errors a write added to a JS/TS file; existing errors and unsupported syntax are ignored. */
export function newSyntaxErrors(cwd: string, file: WrittenFile): string | undefined {
  if (file.after === null || !isJsTsFile(file.path) || file.after.length > MAX_PARSE_CHARS) {
    return undefined;
  }
  const after = syntaxErrorsForJsTs(file.after, file.path);
  if (after.length === 0) return undefined;
  const before =
    file.before === null || file.before.length > MAX_PARSE_CHARS
      ? []
      : syntaxErrorsForJsTs(file.before, file.path);
  if (after.length <= before.length) return undefined;
  const lines = [...new Set(after.map((error) => error.line))].slice(0, 5).join(", ");
  return `Syntax check: ${displayPath(cwd, file.path)} has ${after.length} parse error(s) after this change (${before.length} before), near line ${lines}.`;
}

/**
 * Checks after a successful write: a fast AST syntax check when no language server reported on
 * the change, and the callers of exported signatures the change altered or removed.
 */
export async function postWriteNotes(
  files: readonly WrittenFile[],
  context: PostWriteContext,
  lspReported: boolean,
): Promise<string> {
  const notes: string[] = [];
  if (!lspReported) {
    for (const file of files) {
      const note = newSyntaxErrors(context.cwd, file);
      if (note) notes.push(note);
    }
  }
  const tracker = context.reads as { wasRead?(path: string): boolean } | undefined;
  const wasRead = tracker?.wasRead?.bind(tracker);
  for (const file of files.slice(0, MAX_RIPPLE_FILES)) {
    if (file.before === null || file.after === null || context.signal?.aborted) continue;
    const checklist = await computeRippleChecklist({
      cwd: context.cwd,
      filePath: file.path,
      before: file.before,
      after: file.after,
      ...(context.diagnostics ? { diagnostics: context.diagnostics } : {}),
      ...(context.signal ? { signal: context.signal } : {}),
      ...(wasRead ? { visited: wasRead } : {}),
    });
    if (checklist) notes.push(checklist);
  }
  return notes.join("\n\n");
}
