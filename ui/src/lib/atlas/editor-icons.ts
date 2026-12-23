import Add01Icon from "@hugeicons/core-free-icons/Add01Icon";
import AiBrain01Icon from "@hugeicons/core-free-icons/AiBrain01Icon";
import ArrowDown01Icon from "@hugeicons/core-free-icons/ArrowDown01Icon";
import ArrowLeft01Icon from "@hugeicons/core-free-icons/ArrowLeft01Icon";
import CheckIcon from "@hugeicons/core-free-icons/CheckIcon";
import CheckmarkSquare01Icon from "@hugeicons/core-free-icons/CheckmarkSquare01Icon";
import Copy01Icon from "@hugeicons/core-free-icons/Copy01Icon";
import Delete02Icon from "@hugeicons/core-free-icons/Delete02Icon";
import DragDropVerticalIcon from "@hugeicons/core-free-icons/DragDropVerticalIcon";
import Edit02Icon from "@hugeicons/core-free-icons/Edit02Icon";
import File01Icon from "@hugeicons/core-free-icons/File01Icon";
import Heading01Icon from "@hugeicons/core-free-icons/Heading01Icon";
import Heading02Icon from "@hugeicons/core-free-icons/Heading02Icon";
import Heading03Icon from "@hugeicons/core-free-icons/Heading03Icon";
import LeftToRightListBulletIcon from "@hugeicons/core-free-icons/LeftToRightListBulletIcon";
import LeftToRightListNumberIcon from "@hugeicons/core-free-icons/LeftToRightListNumberIcon";
import Link01Icon from "@hugeicons/core-free-icons/Link01Icon";
import MinusSignIcon from "@hugeicons/core-free-icons/MinusSignIcon";
import MoreHorizontalIcon from "@hugeicons/core-free-icons/MoreHorizontalIcon";
import QuoteDownIcon from "@hugeicons/core-free-icons/QuoteDownIcon";
import Redo02Icon from "@hugeicons/core-free-icons/Redo02Icon";
import SentIcon from "@hugeicons/core-free-icons/SentIcon";
import SourceCodeIcon from "@hugeicons/core-free-icons/SourceCodeIcon";
import StarIcon from "@hugeicons/core-free-icons/StarIcon";
import Table01Icon from "@hugeicons/core-free-icons/Table01Icon";
import TextBoldIcon from "@hugeicons/core-free-icons/TextBoldIcon";
import TextIcon from "@hugeicons/core-free-icons/TextIcon";
import TextItalicIcon from "@hugeicons/core-free-icons/TextItalicIcon";
import TextStrikethroughIcon from "@hugeicons/core-free-icons/TextStrikethroughIcon";
import Undo02Icon from "@hugeicons/core-free-icons/Undo02Icon";
import WorkflowSquare01Icon from "@hugeicons/core-free-icons/WorkflowSquare01Icon";

/** Editor-only glyphs, from the one icon library the app already uses. */
export const icons = {
  plus: Add01Icon,
  brain: AiBrain01Icon,
  down: ArrowDown01Icon,
  back: ArrowLeft01Icon,
  check: CheckIcon,
  todo: CheckmarkSquare01Icon,
  copy: Copy01Icon,
  delete: Delete02Icon,
  grip: DragDropVerticalIcon,
  edit: Edit02Icon,
  page: File01Icon,
  h1: Heading01Icon,
  h2: Heading02Icon,
  h3: Heading03Icon,
  bullet: LeftToRightListBulletIcon,
  number: LeftToRightListNumberIcon,
  link: Link01Icon,
  divider: MinusSignIcon,
  more: MoreHorizontalIcon,
  quote: QuoteDownIcon,
  redo: Redo02Icon,
  send: SentIcon,
  star: StarIcon,
  code: SourceCodeIcon,
  table: Table01Icon,
  bold: TextBoldIcon,
  text: TextIcon,
  italic: TextItalicIcon,
  strike: TextStrikethroughIcon,
  diagram: WorkflowSquare01Icon,
  undo: Undo02Icon,
};
export type EditorIcon = keyof typeof icons;

const attributes: Record<string, string> = {
  strokeWidth: "stroke-width",
  strokeLinecap: "stroke-linecap",
  strokeLinejoin: "stroke-linejoin",
  fillRule: "fill-rule",
  clipRule: "clip-rule",
};

/** The same glyph for DOM built outside Svelte (CodeMirror widgets and completions). */
export function glyph(name: EditorIcon, size = 15) {
  const namespace = "http://www.w3.org/2000/svg";
  const svg = document.createElementNS(namespace, "svg");
  for (const [key, value] of Object.entries({ viewBox: "0 0 24 24", fill: "none" }))
    svg.setAttribute(key, value);
  svg.setAttribute("width", String(size));
  svg.setAttribute("height", String(size));
  svg.setAttribute("aria-hidden", "true");
  for (const [tag, values] of icons[name]) {
    const node = document.createElementNS(namespace, tag);
    for (const [key, value] of Object.entries(values))
      if (key !== "key") node.setAttribute(attributes[key] ?? key, String(value));
    svg.append(node);
  }
  return svg;
}
