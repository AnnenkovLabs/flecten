import type { editor as MonacoEditor } from "monaco-editor";
import { editorLanguage } from "./editor";
import { initMonaco } from "./monaco";

const models = new Map<string, MonacoEditor.ITextModel>();
/** The indent size the person chose, to tell a change of it from a repeated call. */
let preferred = 0;

/** `make` takes only tabs and `gofmt` writes them; any other file says by its own lines. */
function indent(model: MonacoEditor.ITextModel, path: string, tabSize: number): void {
  const language = editorLanguage(path);
  preferred = tabSize;
  if (language.label === "Makefile") model.updateOptions({ tabSize, insertSpaces: false });
  else model.detectIndentation(language.id !== "go", tabSize);
}

function modelUri(path: string): ReturnType<ReturnType<typeof initMonaco>["Uri"]["parse"]> {
  const monaco = initMonaco();
  const normalized = path.startsWith("/") ? path : `/${path}`;
  return monaco.Uri.from({ scheme: "flecten", authority: "workspace", path: normalized });
}

/**
 * Shared Monaco text model pool keyed by workspace-relative path.
 * Sharing models across tabs and split editors preserves native undo stacks
 * and keeps split panes synchronized live just like VS Code.
 */
export function acquireModel(path: string, text: string, tabSize: number): MonacoEditor.ITextModel {
  const monaco = initMonaco();
  const existing = models.get(path);
  if (existing && !existing.isDisposed()) return existing;
  const uri = modelUri(path);
  const previous = monaco.editor.getModel(uri);
  if (previous && !previous.isDisposed()) previous.dispose();
  const languageId = editorLanguage(path).id;
  const model = monaco.editor.createModel(text, languageId, uri);
  model.setEOL(
    text.includes("\r\n")
      ? monaco.editor.EndOfLineSequence.CRLF
      : monaco.editor.EndOfLineSequence.LF,
  );
  indent(model, path, tabSize);
  models.set(path, model);
  return model;
}

/** Apply an external disk reload without pushing a spurious user edit onto the undo stack. */
export function syncModelText(model: MonacoEditor.ITextModel, text: string): void {
  if (model.getValue() === text) return;
  const monaco = initMonaco();
  // `setValue` sends every caret to the top of the file.
  const views = monaco.editor
    .getEditors()
    .filter((editor) => editor.getModel() === model)
    .map((editor) => ({ editor, state: editor.saveViewState() }));
  model.setEOL(
    text.includes("\r\n")
      ? monaco.editor.EndOfLineSequence.CRLF
      : monaco.editor.EndOfLineSequence.LF,
  );
  model.setValue(text);
  for (const { editor, state } of views) if (state) editor.restoreViewState(state);
}

/** Dispose models whose tabs were closed so undo buffers do not leak memory. */
export function releaseClosedModels(openPaths: readonly string[]): void {
  const keep = new Set(openPaths);
  for (const [path, model] of models) {
    if (keep.has(path)) continue;
    models.delete(path);
    if (!model.isDisposed()) model.dispose();
  }
}

export function updateModelTabSize(tabSize: number): void {
  if (tabSize === preferred) return;
  preferred = tabSize;
  for (const model of models.values()) {
    if (!model.isDisposed()) model.updateOptions({ tabSize });
  }
}
