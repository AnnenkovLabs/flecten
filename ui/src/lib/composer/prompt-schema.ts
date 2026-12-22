import { type Extensions, Mark, Node } from "@tiptap/core";
import { promptEditing } from "./prompt-keys";

const Document = Node.create({ name: "doc", topNode: true, content: "block+" });
const Text = Node.create({ name: "text", group: "inline" });

/** Above either size a paragraph is one chunk of a large paste, and may be skipped off screen. */
const BULK_CHARS = 1_000;
const BULK_LINES = 20;

const Paragraph = Node.create({
  name: "paragraph",
  group: "block",
  content: "inline*",
  whitespace: "pre",
  parseHTML: () => [{ tag: "p" }],
  renderHTML({ node }) {
    const lines = node.textContent.split("\n").length;
    if (node.content.size < BULK_CHARS && lines < BULK_LINES) return ["p", 0];
    return ["p", { class: "is-bulk", style: `--lines:${lines}` }, 0];
  },
});

const Heading = Node.create({
  name: "heading",
  group: "block",
  content: "inline*",
  whitespace: "pre",
  defining: true,
  addAttributes: () => ({ level: { default: 1 } }),
  parseHTML: () => [1, 2, 3, 4, 5, 6].map((level) => ({ tag: `h${level}`, attrs: { level } })),
  renderHTML: ({ node }) => [`h${Math.min(6, Math.max(1, Number(node.attrs.level) || 1))}`, 0],
});

const CodeBlock = Node.create({
  name: "codeBlock",
  group: "block",
  content: "text*",
  marks: "",
  code: true,
  defining: true,
  whitespace: "pre",
  addAttributes: () => ({ language: { default: "" } }),
  parseHTML: () => [
    {
      tag: "pre",
      preserveWhitespace: "full",
      getAttrs: (node) => ({ language: node.getAttribute("data-language") ?? "" }),
    },
  ],
  renderHTML({ node }) {
    const language = String(node.attrs.language);
    return [
      "pre",
      language ? { "data-language": language } : {},
      ["code", language ? { class: `language-${language}` } : {}, 0],
    ];
  },
});

const Blockquote = Node.create({
  name: "blockquote",
  group: "block",
  content: "block+",
  defining: true,
  parseHTML: () => [{ tag: "blockquote" }],
  renderHTML: () => ["blockquote", 0],
});

const BulletList = Node.create({
  name: "bulletList",
  group: "block",
  content: "listItem+",
  parseHTML: () => [{ tag: "ul" }],
  renderHTML: () => ["ul", 0],
});

const OrderedList = Node.create({
  name: "orderedList",
  group: "block",
  content: "listItem+",
  addAttributes: () => ({ start: { default: 1 } }),
  parseHTML: () => [
    { tag: "ol", getAttrs: (node) => ({ start: Number(node.getAttribute("start") ?? 1) || 1 }) },
  ],
  renderHTML: ({ node }) => ["ol", { start: node.attrs.start }, 0],
});

const ListItem = Node.create({
  name: "listItem",
  content: "block+",
  defining: true,
  addAttributes: () => ({ checked: { default: null } }),
  parseHTML: () => [
    {
      tag: "li",
      getAttrs: (node) => {
        const checked = node.getAttribute("data-checked");
        return { checked: checked === null ? null : checked === "true" };
      },
    },
  ],
  renderHTML({ node }) {
    const checked = node.attrs.checked;
    if (checked === null) return ["li", 0];
    return ["li", { "data-checked": String(checked), class: "is-task" }, ["div", 0]];
  },
});

const Table = Node.create({
  name: "table",
  group: "block",
  content: "tableRow+",
  isolating: true,
  // What prosemirror-tables reads off the node specs; TipTap passes it on only from here.
  extendNodeSchema: (extension) => {
    const role = { table: "table", tableRow: "row", tableCell: "cell" }[extension.name];
    return role ? { tableRole: role } : {};
  },
  parseHTML: () => [{ tag: "table" }],
  renderHTML: () => ["div", { class: "prompt-table" }, ["table", ["tbody", 0]]],
});

const TableRow = Node.create({
  name: "tableRow",
  content: "tableCell+",
  parseHTML: () => [{ tag: "tr" }],
  renderHTML: () => ["tr", 0],
});

const TableCell = Node.create({
  name: "tableCell",
  content: "inline*",
  whitespace: "pre",
  isolating: true,
  addAttributes: () => ({
    header: { default: false },
    colspan: { default: 1 },
    rowspan: { default: 1 },
    colwidth: { default: null },
  }),
  parseHTML: () => [{ tag: "td" }, { tag: "th", attrs: { header: true } }],
  renderHTML: ({ node }) => [node.attrs.header ? "th" : "td", 0],
});

// T3Code's composer uses an inline atom with a basename label and a separate source path.
const Mention = Node.create({
  name: "mention",
  group: "inline",
  inline: true,
  atom: true,
  selectable: true,
  addAttributes: () => ({
    path: { default: "" },
    kind: { default: "file" },
    context: { default: null },
    label: { default: null },
  }),
  parseHTML: () => [
    {
      tag: "span[data-mention]",
      getAttrs: (node) => {
        const path = node.getAttribute("data-path");
        return path ? { path, kind: node.getAttribute("data-kind") ?? "file" } : false;
      },
    },
  ],
  renderHTML({ node }) {
    const path = String(node.attrs.path);
    const name =
      node.attrs.label ?? path.slice(Math.max(path.lastIndexOf("/"), path.lastIndexOf("\\")) + 1);
    return [
      "span",
      {
        "data-mention": "",
        "data-path": path,
        "data-kind": node.attrs.kind,
        class: "prompt-mention",
        contenteditable: "false",
        "data-tooltip": path,
        "aria-label": path,
        dir: "ltr",
      },
      ...(node.attrs.kind === "image"
        ? []
        : [["span", { class: "prompt-mention-mark", "aria-hidden": "true" }, "@"]]),
      ["span", { class: "prompt-mention-name" }, name],
    ];
  },
  renderText: ({ node }) => `@${String(node.attrs.path)}`,
});

export const LINK_PROTOCOLS = new Set(["http:", "https:", "mailto:"]);

/** Only absolute web and mail links survive, whether they come from a paste or from storage. */
export function safeHref(value: unknown): string | null {
  if (typeof value !== "string") return null;
  try {
    return LINK_PROTOCOLS.has(new URL(value).protocol) ? value : null;
  } catch {
    return null;
  }
}

// Declaration order is the DOM nesting order, outermost first.
const Link = Mark.create({
  name: "link",
  inclusive: false,
  addAttributes: () => ({ href: { default: "" } }),
  parseHTML: () => [
    {
      tag: "a[href]",
      getAttrs: (node) => {
        const href = safeHref(node.getAttribute("href"));
        return href ? { href } : false;
      },
    },
  ],
  renderHTML: ({ mark }) => {
    const href = safeHref(mark.attrs.href);
    return ["a", href ? { href, rel: "noreferrer noopener" } : {}, 0];
  },
});
/** A mark drawn as one element, also recognised when the browser edits the DOM itself. */
const mark = (name: string, tags: readonly string[]) =>
  Mark.create({
    name,
    parseHTML: () => tags.map((tag) => ({ tag })),
    renderHTML: () => [tags[0] ?? "span", 0],
  });
const Bold = mark("bold", ["strong", "b"]);
const Italic = mark("italic", ["em", "i"]);
const Strike = mark("strike", ["s", "del"]);
const Code = mark("code", ["code"]);
/** Invisible: which characters voice input wrote. */
const Dictated = Mark.create({
  name: "dictated",
  inclusive: false,
  parseHTML: () => [{ tag: "span[data-dictated]" }],
  renderHTML: () => ["span", { "data-dictated": "" }, 0],
});

export const promptNodes: Extensions = [
  Document,
  Paragraph,
  Text,
  Heading,
  CodeBlock,
  Blockquote,
  BulletList,
  OrderedList,
  ListItem,
  Table,
  TableRow,
  TableCell,
  Mention,
  Link,
  Bold,
  Italic,
  Strike,
  Code,
  Dictated,
];

/** Everything the editor runs: the schema and how it is edited. */
export const promptExtensions: Extensions = [...promptNodes, promptEditing];
