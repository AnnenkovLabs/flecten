// The `/` menu and the `[[` page list, both CodeMirror completions.
import {
  acceptCompletion,
  autocompletion,
  type Completion,
  type CompletionContext,
  completionKeymap,
  startCompletion,
} from "@codemirror/autocomplete";
import { Prec } from "@codemirror/state";
import { type EditorView, keymap } from "@codemirror/view";
import type { MessageKey } from "../i18n/catalogs";
import { t } from "../i18n.svelte";
import { inCode, type Kind, linePrefix, turnInto } from "./editor-blocks";
import { type EditorIcon, glyph } from "./editor-icons";
import { enterTable } from "./editor-table-view";
import { matches, type PageLink, wikiQuery } from "./links";

/** The blocks a line can turn into, also offered by the toolbar and the block menu. */
export const basic: { kind: Kind; label: MessageKey; icon: EditorIcon; hint: string }[] = [
  { kind: "text", label: "Text", icon: "text", hint: "" },
  { kind: "h1", label: "Heading 1", icon: "h1", hint: "#" },
  { kind: "h2", label: "Heading 2", icon: "h2", hint: "##" },
  { kind: "h3", label: "Heading 3", icon: "h3", hint: "###" },
  { kind: "todo", label: "To-do list", icon: "todo", hint: "[]" },
  { kind: "bullet", label: "Bulleted list", icon: "bullet", hint: "-" },
  { kind: "number", label: "Numbered list", icon: "number", hint: "1." },
  { kind: "quote", label: "Quote", icon: "quote", hint: ">" },
];

/** Puts a block in place of an empty line, or after the line that has text, set off by blank lines. */
export function insertBlock(view: EditorView, pos: number, snippet: string, caret: number) {
  const { state } = view;
  const line = state.doc.lineAt(pos);
  const blank = !state.doc.sliceString(linePrefix(state, line).end, line.to).trim();
  const above = blank ? (line.number > 1 ? state.doc.line(line.number - 1).text : "") : line.text;
  const below = line.number < state.doc.lines ? state.doc.line(line.number + 1).text : "";
  const before = blank ? (above.trim() ? "\n" : "") : "\n\n";
  const after = below.trim() ? "\n" : "";
  const from = blank ? line.from : line.to;
  view.dispatch({
    changes: { from, to: line.to, insert: before + snippet + after },
    selection: { anchor: from + before.length + caret },
    scrollIntoView: true,
    userEvent: "input.complete",
  });
  return from + before.length;
}

export interface SlashHost {
  pages: () => PageLink[];
  subpage: ((title: string) => Promise<string | undefined>) | undefined;
}

type Option = Completion & { glyph?: EditorIcon | undefined; emoji?: string | undefined };

function items(host: SlashHost) {
  const erase = (view: EditorView, from: number, to: number) =>
    view.dispatch({
      changes: { from, to },
      selection: { anchor: from },
      userEvent: "input.complete",
    });
  const block =
    (snippet: string, caret: number) => (view: EditorView, from: number, to: number) => {
      erase(view, from, to);
      return insertBlock(view, from, snippet, caret);
    };
  const entry = (
    label: MessageKey,
    icon: EditorIcon,
    hint: string,
    group: 1 | 2,
    apply: (view: EditorView, from: number, to: number) => unknown,
  ) => ({ key: label, icon, hint, group, apply });
  return [
    ...basic.map(({ label, icon, hint, kind }) =>
      entry(label, icon, hint, 1, (view, from, to) => {
        const removed = view.state.update({ changes: { from, to } }).state;
        view.dispatch(
          { changes: { from, to } },
          { changes: turnInto(removed, from, from, kind), sequential: true },
          { userEvent: "input.complete" },
        );
      }),
    ),
    entry("Divider", "divider", "---", 1, block("---\n", 4)),
    ...(host.subpage
      ? [
          entry("Subpage", "page", "", 2, (view, from, to) => {
            erase(view, from, to);
            // An empty title: the shell names the new page as it names every untitled one.
            void host.subpage?.("").then((target) => {
              if (!target) return;
              const link = `[[${target}]]`;
              insertBlock(view, Math.min(from, view.state.doc.length), link, link.length);
            });
          }),
        ]
      : []),
    entry("Link to page", "link", "[[", 2, (view, from, to) => {
      view.dispatch({
        changes: { from, to, insert: "[[" },
        selection: { anchor: from + 2 },
        userEvent: "input.complete",
      });
      startCompletion(view);
    }),
    entry("Table", "table", "", 2, (view, from, to) => {
      const at = block("|   |   |   |\n| --- | --- | --- |\n|   |   |   |", 0)(view, from, to);
      enterTable(view, at, "first");
    }),
    entry("Code", "code", "```", 2, block("```\n\n```", 4)),
    entry("Diagram", "diagram", "", 2, block("```mermaid\nflowchart LR\n  A --> B\n```", 33)),
  ];
}

const INSERTS: MessageKey[] = [
  "Table",
  "Divider",
  "Quote",
  "Code",
  "Diagram",
  "Link to page",
  "Subpage",
];

/** The same insertions for the toolbar, at the caret. */
export function insertions(host: SlashHost) {
  const all = items(host);
  return INSERTS.flatMap((key) => all.find((item) => item.key === key) ?? []).map((item) => ({
    label: t(item.key),
    icon: item.icon,
    run: (view: EditorView) => {
      const at = view.state.selection.main.head;
      view.focus();
      // In the slash menu a quote turns the line; from the toolbar it is a new block.
      if (item.key === "Quote") insertBlock(view, at, "> ", 2);
      else item.apply(view, at, at);
    },
  }));
}

export function slashMenu(host: SlashHost) {
  function slash(context: CompletionContext) {
    const line = context.state.doc.lineAt(context.pos);
    const before = line.text.slice(0, context.pos - line.from);
    const start = before.lastIndexOf("/");
    if (start < 0 || (start && before[start - 1] !== " ")) return null;
    const query = before.slice(start + 1).toLowerCase();
    if (query.startsWith(" ") || query.length > 30 || inCode(context.state, context.pos))
      return null;
    const options: Option[] = items(host)
      // The English name works in every language.
      .filter((i) => [t(i.key), i.key].some((name) => name.toLowerCase().includes(query)))
      .map((i) => ({
        label: t(i.key),
        detail: i.hint,
        glyph: i.icon,
        section: { name: i.group === 1 ? t("Basic blocks") : t("Insert"), rank: i.group },
        apply: (view, _completion, from, to) => void i.apply(view, from, to),
      }));
    return options.length ? { from: line.from + start, filter: false, options } : null;
  }
  function pages(context: CompletionContext) {
    const line = context.state.doc.lineAt(context.pos);
    const match = wikiQuery(line.text, context.pos - line.from);
    if (!match) return null;
    const options: Option[] = matches(host.pages(), match.query).map((page) => ({
      label: page.title,
      glyph: "page",
      emoji: page.icon,
      apply: `[[${page.title}]]`,
    }));
    return { from: line.from + match.start, filter: false, options };
  }
  return [
    autocompletion({
      activateOnTypingDelay: 40,
      defaultKeymap: false,
      icons: false,
      override: [slash, pages],
      tooltipClass: () => "at-menu",
      addToOptions: [
        {
          position: 20,
          render(completion: Option) {
            const icon = document.createElement("span");
            icon.className = "at-menu-icon";
            if (completion.emoji) icon.textContent = completion.emoji;
            else if (completion.glyph) icon.append(glyph(completion.glyph, 16));
            return icon;
          },
        },
      ],
    }),
    Prec.highest(keymap.of([{ key: "Enter", run: acceptCompletion }, ...completionKeymap])),
  ];
}
