import { acceptCompletion, autocompletion, completionKeymap } from "@codemirror/autocomplete";
import { defaultKeymap, history, historyKeymap } from "@codemirror/commands";
import { markdown } from "@codemirror/lang-markdown";
import { type ChangeSet, EditorState, Prec, Transaction } from "@codemirror/state";
import { EditorView, keymap } from "@codemirror/view";
import { GFM } from "@lezer/markdown";
import { openExternal } from "../desktop";
import { newline } from "./frontmatter";
import { matches, type PageLink, resolvePage, wikiQuery } from "./links";
import { preview, wiki } from "./preview";

interface Options {
  file: string;
  text: string;
  pages: () => PageLink[];
  open: (target: string) => void;
  change: (text: string) => void;
  select: (selection: string) => void;
}

// CM indexes line breaks as one character. Splice into the original bytes outside changed ranges.
function patch(raw: string, changes: ChangeSet) {
  const eol = newline(raw);
  const starts = [0];
  for (let i = 0; i < raw.length; i++) if (raw[i] === "\n") starts.push(i + 1);
  const offsets: number[] = [];
  let offset = 0;
  for (const start of starts) {
    if (start > 1 && raw[start - 2] === "\r") offset++;
    offsets.push(offset);
  }
  const index = (pos: number) => {
    let line = 0;
    while (line + 1 < starts.length && (starts[line + 1] ?? 0) - (offsets[line + 1] ?? 0) <= pos)
      line++;
    return pos + (offsets[line] ?? 0);
  };
  let result = "",
    last = 0;
  changes.iterChanges((from, to, _a, _b, inserted) => {
    result += raw.slice(last, index(from)) + inserted.sliceString(0, inserted.length, eol);
    last = index(to);
  });
  return result + raw.slice(last);
}

export function editor(parent: HTMLElement, options: Options) {
  let raw = options.text;
  let syncing = false;
  const view = new EditorView({
    parent,
    state: EditorState.create({
      doc: raw,
      extensions: [
        markdown({ extensions: [GFM, wiki] }),
        EditorView.lineWrapping,
        history(),
        preview(options.file, (target) => !!resolvePage(options.pages(), target)),
        autocompletion({
          activateOnTypingDelay: 40,
          defaultKeymap: false,
          override: [
            (ctx) => {
              const line = ctx.state.doc.lineAt(ctx.pos);
              const match = wikiQuery(line.text, ctx.pos - line.from);
              if (!match) return null;
              return {
                from: line.from + match.start,
                filter: false,
                options: matches(options.pages(), match.query).map((page) => ({
                  label: page.title,
                  detail: page.path,
                  apply: `[[${page.title}]]`,
                })),
              };
            },
          ],
        }),
        Prec.highest(keymap.of([{ key: "Enter", run: acceptCompletion }, ...completionKeymap])),
        keymap.of([...defaultKeymap, ...historyKeymap]),
        EditorView.domEventHandlers({
          mousedown(event, view) {
            const target =
              event.target instanceof Element
                ? event.target.closest<HTMLElement>("[data-wiki],[data-href]")
                : null;
            if (!target) return false;
            const pos = view.posAtDOM(target);
            const line = view.state.doc.lineAt(pos);
            const cursor = view.state.selection.main.head;
            if (
              view.hasFocus &&
              !event.ctrlKey &&
              !event.metaKey &&
              cursor >= line.from &&
              cursor <= line.to
            )
              return false;
            if (target.dataset.wiki) options.open(target.dataset.wiki);
            else if (
              target.dataset.href &&
              URL.canParse(target.dataset.href) &&
              ["http:", "https:"].includes(new URL(target.dataset.href).protocol)
            )
              void openExternal(target.dataset.href);
            return true;
          },
        }),
        EditorView.updateListener.of((update) => {
          if (update.docChanged && !syncing) {
            raw = patch(raw, update.changes);
            options.change(raw);
          }
          if (update.selectionSet || update.docChanged) {
            const { from, to } = update.state.selection.main;
            options.select(update.state.doc.sliceString(from, to));
          }
        }),
      ],
    }),
  });
  return {
    destroy: () => view.destroy(),
    sync(text: string) {
      if (text === raw) return;
      raw = text;
      const pos = Math.min(view.state.selection.main.head, view.state.toText(text).length);
      syncing = true;
      view.dispatch({
        changes: { from: 0, to: view.state.doc.length, insert: text },
        selection: { anchor: pos },
        annotations: Transaction.addToHistory.of(false),
      });
      syncing = false;
    },
  };
}
