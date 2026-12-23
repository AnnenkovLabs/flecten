/** One end of a selection: the row's position in the thread and the exact DOM boundary. */
export interface CopyPoint {
  index: number;
  node: Node;
  offset: number;
}

export interface CopyRows {
  /** The row on screen, when it is mounted. */
  live(index: number): HTMLElement | null;
  /** Renders an unmounted row into a new slot; the returned function destroys it. */
  render(index: number): { slot: HTMLElement; destroy(): void };
}

type Row = ReturnType<CopyRows["render"]>;

export interface Copied {
  text: string;
  html: string;
}

const SLICE_MS = 16;
const KEPT_TAGS = new Set(
  "A B BLOCKQUOTE BR CODE DD DEL DL DT EM H1 H2 H3 H4 H5 H6 HR I IMG KBD LI MARK OL P PRE S STRONG SUB SUP TABLE TBODY TD TFOOT TH THEAD TR U UL".split(
    " ",
  ),
);
const KEPT_ATTRIBUTES = ["href", "src", "alt", "colspan", "rowspan", "start"];
const VOID_TAGS = new Set(["BR", "HR", "IMG"]);

const escapeText = (value: string) =>
  value.replaceAll("&", "&amp;").replaceAll("<", "&lt;").replaceAll('"', "&quot;");

function htmlOf(node: Node, range: Range, preserved: boolean): string {
  if (!range.intersectsNode(node)) return "";
  if (node.nodeType === Node.TEXT_NODE) {
    const text = node as Text;
    const from = node === range.startContainer ? range.startOffset : 0;
    const to = node === range.endContainer ? range.endOffset : text.data.length;
    return escapeText(text.data.slice(from, to));
  }
  if (!(node instanceof HTMLElement)) return "";
  const style = getComputedStyle(node);
  if (style.display === "none" || style.visibility === "hidden" || style.userSelect === "none")
    return "";
  const pre = style.whiteSpaceCollapse !== "collapse";
  const closed = node instanceof HTMLDetailsElement && !node.open;
  let inner = "";
  for (const child of node.childNodes) {
    if (!closed || child.nodeName === "SUMMARY") inner += htmlOf(child, range, pre);
  }
  if (!inner && !VOID_TAGS.has(node.tagName)) return "";
  const tag = KEPT_TAGS.has(node.tagName)
    ? node.tagName.toLowerCase()
    : style.display === "inline" || style.display === "contents"
      ? ""
      : "div";
  const wrap = pre && !preserved ? ' style="white-space:pre-wrap"' : "";
  if (!tag) return wrap ? `<span${wrap}>${inner}</span>` : inner;
  const attributes = KEPT_ATTRIBUTES.map((name) => {
    const value = node.getAttribute(name);
    return value === null ? "" : ` ${name}="${escapeText(value)}"`;
  }).join("");
  const open = `<${tag}${attributes}${wrap}>`;
  return VOID_TAGS.has(node.tagName) ? open : `${open}${inner}</${tag}>`;
}

/** What a tag stands for: the address, the path or the mention that was really written. */
function tagSource(tag: HTMLElement): string {
  if (tag.dataset.path) return `@${tag.dataset.path}`;
  if (tag.matches(".link-tag")) return tag.getAttribute("href") ?? "";
  const place = tag.dataset.tooltip ?? "";
  // A file link with words of its own keeps them.
  return place.endsWith(tag.textContent ?? "") ? place : "";
}

const TAGS = "a.link-tag, a.file-chip, .prompt-mention";

/** Tags lying inside a range whole; a tag cut by the selection is only its visible letters. */
function tagsIn(range: Range): HTMLElement[] {
  const root = range.commonAncestorContainer;
  if (!(root instanceof Element)) return [];
  return [...root.querySelectorAll<HTMLElement>(TAGS)].filter(
    (tag) =>
      range.intersectsNode(tag) &&
      !tag.contains(range.startContainer) &&
      !tag.contains(range.endContainer),
  );
}

/** Reads a range while its tags spell out their sources, in one step without a repaint. */
function withTagSources<T>(range: Range, read: () => T): T {
  const changed: [Text, string][] = [];
  for (const tag of tagsIn(range)) {
    const label = tag.firstChild;
    const source = tagSource(tag);
    if (!(label instanceof Text) || !source) continue;
    changed.push([label, label.data]);
    label.data = source;
  }
  try {
    return read();
  } finally {
    for (const [label, data] of changed) label.data = data;
  }
}

/** Moves an end that stands at the edge of a tag outside it, so the tag counts as whole. */
function aroundTags(range: Range): Range {
  const wide = range.cloneRange();
  const tagOf = (node: Node) => (node instanceof Text ? node.parentElement?.closest(TAGS) : null);
  const first = tagOf(range.startContainer);
  const last = tagOf(range.endContainer);
  if (first && range.startOffset === 0) wide.setStartBefore(first);
  if (last && range.endOffset === (range.endContainer as Text).data.length) wide.setEndAfter(last);
  return wide;
}

/** A selection as the person sees it, with every tag as its source. */
export function selectedText(range: Range): string {
  const read = reader();
  const text = read.text(aroundTags(range));
  read.done();
  return text;
}

/** The selected text with every tag as its source, or null when it holds no tags. */
export function copyTags(range: Range): Copied | null {
  const wide = aroundTags(range);
  if (!tagsIn(wide).length) return null;
  const read = reader();
  const text = read.text(wide);
  const root = wide.commonAncestorContainer;
  const html = withTagSources(wide, () => htmlOf(root, wide, false));
  read.done();
  return { text, html };
}

/** The browser's own plain text for a range; the person's selection is put back at once. */
function reader() {
  const selection = document.getSelection() as Selection;
  const { anchorNode, anchorOffset, focusNode, focusOffset } = selection;
  const focused = document.activeElement;
  return {
    text(range: Range): string {
      selection.removeAllRanges();
      selection.addRange(range);
      return withTagSources(range, () => selection.toString());
    },
    done(): void {
      if (anchorNode?.isConnected && focusNode?.isConnected)
        selection.setBaseAndExtent(anchorNode, anchorOffset, focusNode, focusOffset);
      else selection.removeAllRanges();
      if (focused instanceof HTMLElement && document.activeElement !== focused)
        focused.focus({ preventScroll: true });
    },
  };
}

function trimLineEnd(text: string): string {
  let end = text.length;
  while (end > 0 && text[end - 1] === "\n") end -= 1;
  return text.slice(0, end);
}

function span(start: [Node, number], end: [Node, number]): Range {
  const range = document.createRange();
  range.setStart(...start);
  range.setEnd(...end);
  return range;
}

function whole(node: Node): Range {
  const range = document.createRange();
  range.selectNodeContents(node);
  return range;
}

/**
 * Serializes a selection that crosses unmounted rows the way a native copy of mounted rows reads:
 * rows are laid out in `host` in slices, read through the browser's selection, and removed again.
 * The first and last rows are on screen and are cut at the exact character.
 */
export async function copyRows(
  host: HTMLElement,
  rows: CopyRows,
  from: CopyPoint,
  to: CopyPoint,
): Promise<Copied> {
  const first = rows.live(from.index);
  const last = rows.live(to.index);
  if (!first || !last) throw new Error("selection rows are not mounted");
  const head = span([from.node, from.offset], [first, first.childNodes.length]);
  const tail = span([last, 0], [to.node, to.offset]);
  // The ends are read now: the person may scroll or click while the middle is prepared.
  const read = reader();
  const headText = read.text(head);
  const tailText = read.text(tail);
  const headHtml = htmlOf(first, head, false);
  const tailHtml = htmlOf(last, tail, false);
  read.done();

  const clone = (slot: HTMLElement) => {
    const copy = slot.cloneNode(true) as HTMLElement;
    for (const frame of copy.querySelectorAll("iframe")) frame.remove();
    return { slot: copy, destroy() {} };
  };
  const take = (index: number) => {
    const live = rows.live(index);
    return live ? clone(live) : rows.render(index);
  };
  const texts = [trimLineEnd(headText)];
  const html = [headHtml];
  // The last row with text and the rows after it: the next slice reads its separator against them.
  let context: Row[] = [clone(first)];
  let index = from.index + 1;
  while (index <= to.index) {
    const slice = [...context];
    const began = performance.now();
    host.append(...slice.map((row) => row.slot));
    while (index <= to.index && performance.now() - began < SLICE_MS) {
      const row = index === to.index ? clone(last) : take(index);
      host.append(row.slot);
      slice.push(row);
      index += 1;
    }
    const end = slice[slice.length - 1] as Row;
    const reading = reader();
    const through = (row: Row) =>
      reading.text(span([(context[0] as Row).slot, 0], [row.slot, row.slot.childNodes.length]));
    const before = trimLineEnd(through(context[context.length - 1] as Row));
    let part = through(end).slice(before.length);
    if (index > to.index) {
      // The last row is in the slice whole, for its separator; its text is swapped for the cut one.
      const full = trimLineEnd(reading.text(whole(end.slot)));
      const at = full ? part.lastIndexOf(full) : part.length;
      part = part.slice(0, at < 0 ? part.length : at) + tailText;
    } else {
      part = trimLineEnd(part);
    }
    // Activity rows have nothing selectable, so they cannot anchor a separator alone.
    const kept = Math.max(
      0,
      slice.findLastIndex((row) => reading.text(whole(row.slot))),
    );
    reading.done();
    texts.push(part);
    for (const row of slice.slice(context.length))
      html.push(
        row === end && index > to.index ? tailHtml : htmlOf(row.slot, whole(row.slot), false),
      );
    for (const [at, row] of slice.entries()) {
      row.slot.remove();
      if (at < kept) row.destroy();
    }
    context = slice.slice(kept);
    if (index <= to.index) await new Promise((resolve) => setTimeout(resolve));
  }
  for (const row of context) row.destroy();
  return { text: texts.join(""), html: html.map((part) => `<div>${part}</div>`).join("") };
}
