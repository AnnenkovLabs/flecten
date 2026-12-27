import { defaultKeymap, history, historyKeymap } from "@codemirror/commands";
import { markdown } from "@codemirror/lang-markdown";
import { EditorState, Prec, Transaction } from "@codemirror/state";
import { EditorView, keymap, placeholder, ViewPlugin } from "@codemirror/view";
import { GFM } from "@lezer/markdown";
import { patch } from "./editor-blocks";
import { clampCaret, editorKeys } from "./editor-keys";
import { type SlashHost, slashMenu } from "./editor-slash";
import { engage, engaged, type PreviewHost, preview, repaint, touches, wiki } from "./preview";
import { openLink } from "./widgets";

interface Options extends PreviewHost, SlashHost {
  /** Holds the editor and its menus: focus anywhere inside counts as being in the editor. */
  root: HTMLElement;
  text: string;
  placeholder: string | undefined;
  change: (text: string) => void;
  blockMenu: () => void;
  /** Ctrl+K on a selection. */
  link: () => void;
  /** Every update, for overlays placed over the text. */
  updated: () => void;
  /** Keeps a pasted or dropped picture and gives its address from the page. */
  picture?: ((file: File) => Promise<string | undefined>) | undefined;
}

export function editor(parent: HTMLElement, options: Options) {
  let raw = options.text;
  let syncing = false;

  // Focus in a table cell is the cell's business: the text keeps its marks hidden then.
  const focus = ViewPlugin.define((view) => {
    let timer: ReturnType<typeof setTimeout> | undefined;
    const check = () => {
      clearTimeout(timer);
      timer = setTimeout(() => {
        const active = document.activeElement;
        const inside = options.root.contains(active) && !active?.closest(".at-table");
        if (inside !== view.state.field(engaged)) view.dispatch({ effects: engage.of(inside) });
      });
    };
    options.root.addEventListener("focusin", check);
    options.root.addEventListener("focusout", check);
    return {
      destroy() {
        clearTimeout(timer);
        options.root.removeEventListener("focusin", check);
        options.root.removeEventListener("focusout", check);
      },
    };
  });

  /** False when there is no picture to take: the text is pasted or moved as usual. */
  const pictures = (event: Event, data: DataTransfer | null, at?: number) => {
    const files = [...(data?.files ?? [])].filter((file) => file.type.startsWith("image/"));
    const picture = options.picture;
    // A table copied from a spreadsheet brings both its text and a picture of it.
    if (!picture || !files.length || data?.getData("text/plain")) return false;
    event.preventDefault();
    if (at !== undefined) view.dispatch({ selection: { anchor: at } });
    void (async () => {
      for (const file of files) {
        const name = await picture(file);
        if (name)
          view.dispatch({ ...view.state.replaceSelection(`![](${name})`), userEvent: "input" });
      }
    })();
    return true;
  };

  const view: EditorView = new EditorView({
    parent,
    state: EditorState.create({
      doc: raw,
      extensions: [
        markdown({ extensions: [GFM, wiki], addKeymap: false }),
        EditorView.lineWrapping,
        history(),
        preview(options),
        clampCaret,
        focus,
        slashMenu(options),
        Prec.high(editorKeys({ link: () => options.link(), blockMenu: () => options.blockMenu() })),
        keymap.of([...defaultKeymap, ...historyKeymap]),
        ...(options.placeholder ? [placeholder(options.placeholder)] : []),
        EditorView.domEventHandlers({
          paste: (event) => pictures(event, event.clipboardData),
          drop: (event, view) =>
            pictures(
              event,
              event.dataTransfer,
              view.posAtCoords({ x: event.clientX, y: event.clientY }) ?? undefined,
            ),
          mousedown(event, view) {
            const target =
              event.target instanceof Element
                ? event.target.closest<HTMLElement>("[data-wiki],[data-href]")
                : null;
            if (!target) return false;
            const pos = view.posAtDOM(target);
            const length = target.textContent?.length ?? 0;
            const mod = event.ctrlKey || event.metaKey;
            // A link whose source is showing is being edited: a plain click places the caret.
            if (target.dataset.wiki) {
              if (!mod) return false;
              options.open(target.dataset.wiki);
            } else {
              if (!mod && touches(view.state, pos, pos + length)) return false;
              openLink(target.dataset.href);
            }
            event.preventDefault();
            return true;
          },
        }),
        EditorView.updateListener.of((update) => {
          if (update.docChanged && !syncing) {
            raw = patch(raw, update.changes);
            options.change(raw);
          }
          options.updated();
        }),
      ],
    }),
  });
  return {
    view,
    destroy: () => view.destroy(),
    repaint: () => view.dispatch({ effects: repaint.of(null) }),
    sync(text: string) {
      if (text === raw) return;
      raw = text;
      const pos = Math.min(view.state.selection.main.head, view.state.toText(text).length);
      syncing = true;
      view.dispatch({
        changes: { from: 0, to: view.state.doc.length, insert: text },
        selection: { anchor: pos },
        annotations: Transaction.addToHistory.of(false),
        filter: false,
      });
      syncing = false;
    },
  };
}
