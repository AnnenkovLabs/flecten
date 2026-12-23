import { type EditorView, WidgetType } from "@codemirror/view";
import { copyText } from "../clipboard.svelte";
import { openExternal } from "../desktop";
import { t } from "../i18n.svelte";
import { workspaceMediaUrl } from "../ide/media-url";
import { renderMermaid } from "../markdown/mermaid";
import { around, treeOf } from "./editor-blocks";
import { glyph } from "./editor-icons";
import type { PageLink } from "./links";

/** A button inside the text: it never takes the caret away. */
export function control(label: string, className: string, run: () => void) {
  const button = document.createElement("button");
  button.type = "button";
  button.className = className;
  button.setAttribute("aria-label", label);
  button.dataset.tooltip = label;
  button.onmousedown = (event) => event.preventDefault();
  button.onclick = run;
  return button;
}

export function openLink(href: string | undefined) {
  if (href && URL.canParse(href) && ["http:", "https:"].includes(new URL(href).protocol))
    void openExternal(href);
}

/** The hidden `- `, `1. ` or `- [ ] ` of a list line. */
export class Marker extends WidgetType {
  constructor(
    readonly kind: "bullet" | "number" | "todo",
    readonly label: string,
    readonly checked = false,
  ) {
    super();
  }
  override eq(other: Marker) {
    return other.kind === this.kind && other.label === this.label && other.checked === this.checked;
  }
  toDOM(view: EditorView) {
    const node = document.createElement("span");
    node.className = `at-marker at-marker-${this.kind}`;
    if (this.kind !== "todo") {
      node.textContent = this.label;
      return node;
    }
    const box = document.createElement("input");
    box.type = "checkbox";
    box.checked = this.checked;
    box.setAttribute("aria-label", t("Done"));
    box.onmousedown = (event) => event.preventDefault();
    box.onchange = () => {
      // The box sits at the start of its line: find the `[ ]` there.
      const line = view.state.doc.lineAt(view.posAtDOM(node));
      const at = line.from + line.text.indexOf("[") + 1;
      view.dispatch({
        changes: { from: at, to: at + 1, insert: box.checked ? "x" : " " },
        userEvent: "input",
      });
    };
    node.append(box);
    return node;
  }
  override ignoreEvent() {
    return this.kind === "todo";
  }
}

/** A wiki link away from the caret: the page's icon and title. */
export class PageChip extends WidgetType {
  constructor(
    readonly target: string,
    readonly page: PageLink | undefined,
    readonly open: (target: string) => void,
  ) {
    super();
  }
  override eq(other: PageChip) {
    return (
      other.target === this.target &&
      other.page?.title === this.page?.title &&
      other.page?.icon === this.page?.icon &&
      !other.page === !this.page
    );
  }
  toDOM() {
    return pageChip(this.target, this.page, this.open);
  }
}

export function pageChip(
  target: string,
  page: PageLink | undefined,
  open: (target: string) => void,
) {
  const node = document.createElement("span");
  node.className = page ? "at-page" : "at-page at-missing";
  node.setAttribute("role", "link");
  node.tabIndex = 0;
  const icon = document.createElement("span");
  icon.className = "at-page-icon";
  const milestone = page?.type === "milestone";
  if (milestone) icon.classList.add("at-page-milestone");
  if (page?.icon) icon.textContent = page.icon;
  else icon.append(glyph(milestone ? "star" : "page", 16));
  node.append(icon, page?.title ?? target);
  node.onmousedown = (event) => {
    event.preventDefault();
    event.stopPropagation();
    open(target);
  };
  node.onkeydown = (event) => {
    if (event.key === "Enter") {
      event.preventDefault();
      open(target);
    }
  };
  return node;
}

export class Rule extends WidgetType {
  override eq() {
    return true;
  }
  toDOM() {
    const node = document.createElement("span");
    node.className = "at-rule";
    node.setAttribute("role", "separator");
    return node;
  }
  override ignoreEvent() {
    return false;
  }
}

export function mediaImage(value: string, file: string) {
  const image = document.createElement("img");
  image.alt = value;
  const url = URL.canParse(value) ? new URL(value) : null;
  if (url?.protocol === "https:" || url?.protocol === "http:") image.src = url.href;
  else if (!url) image.src = workspaceMediaUrl(file.slice(0, file.lastIndexOf("/") + 1) + value);
  return image;
}

export class Media extends WidgetType {
  constructor(
    readonly value: string,
    readonly file: string,
  ) {
    super();
  }
  override eq(other: Media) {
    return other.value === this.value && other.file === this.file;
  }
  toDOM(view: EditorView) {
    const node = document.createElement("span");
    node.className = "at-media";
    const image = mediaImage(this.value, this.file);
    image.onload = () => view.requestMeasure();
    node.append(image);
    return node;
  }
  override ignoreEvent() {
    return false;
  }
}

/** Language label and copy button on the first line of a fenced code block. */
export class CodeHeader extends WidgetType {
  constructor(readonly language: string) {
    super();
  }
  override eq(other: CodeHeader) {
    return other.language === this.language;
  }
  toDOM(view: EditorView) {
    const node = document.createElement("span");
    node.className = "at-code-tools";
    const fence = () => {
      let found = treeOf(view.state).resolveInner(view.posAtDOM(node), -1);
      while (found.name !== "FencedCode" && found.parent) found = found.parent;
      return found.name === "FencedCode" ? found : undefined;
    };
    const language = document.createElement("input");
    language.className = "at-code-language";
    language.value = this.language;
    language.placeholder = t("Language");
    language.spellcheck = false;
    language.size = 10;
    language.setAttribute("aria-label", t("Language"));
    language.onchange = () => {
      const block = fence();
      const mark = block?.getChild("CodeMark");
      if (!block || !mark) return;
      const info = block.getChild("CodeInfo");
      view.dispatch({
        changes: {
          from: info?.from ?? mark.to,
          to: info?.to ?? mark.to,
          insert: language.value.trim(),
        },
        userEvent: "input",
      });
    };
    language.onkeydown = (event) => {
      if (event.key === "Enter" || event.key === "Escape") {
        event.preventDefault();
        view.focus();
      }
    };
    const copy = control(t("Copy code"), "at-code-copy", () => {
      const body = fence()?.getChild("CodeText");
      const text = body ? view.state.doc.sliceString(body.from, body.to) : "";
      void copyText(text).then((copied) => {
        if (copied) copy.replaceChildren(glyph("check", 15));
        setTimeout(() => copy.replaceChildren(glyph("copy", 15)), 1400);
      });
    });
    copy.append(glyph("copy", 15));
    node.append(language, copy);
    return node;
  }
}

// Mermaid variable -> Flecten token. Values are read from the live document so Atlas remaps apply.
const diagramTokens = {
  background: "--bg",
  primaryColor: "--surface",
  primaryTextColor: "--text",
  primaryBorderColor: "--line-strong",
  secondaryColor: "--surface",
  tertiaryColor: "--surface",
  textColor: "--text",
  mainBkg: "--surface",
  nodeBorder: "--line-strong",
  clusterBkg: "--surface",
  clusterBorder: "--line-strong",
  edgeLabelBackground: "--bg",
  lineColor: "--text-2",
  actorBkg: "--surface",
  actorBorder: "--line-strong",
  actorTextColor: "--text",
  signalColor: "--text-2",
  signalTextColor: "--text",
  labelBoxBkgColor: "--surface",
  labelBoxBorderColor: "--line-strong",
  labelTextColor: "--text",
  loopTextColor: "--text",
  noteBkgColor: "--raised",
  noteBorderColor: "--line-strong",
  noteTextColor: "--text",
  activationBkgColor: "--raised",
  activationBorderColor: "--text-2",
  fontFamily: "--font",
};
function diagramSource(source: string, element: Element) {
  const style = getComputedStyle(element);
  const themeVariables = {
    ...Object.fromEntries(
      Object.entries(diagramTokens).map(([key, name]) => [
        key,
        style.getPropertyValue(name).trim(),
      ]),
    ),
    dropShadow: "none",
  };
  return `${source}\n%%{init: ${JSON.stringify({ themeVariables })}}%%`;
}
export class Diagram extends WidgetType {
  constructor(readonly source: string) {
    super();
  }
  override eq(other: Diagram) {
    return other.source === this.source;
  }
  toDOM(view: EditorView) {
    const node = document.createElement("div");
    node.className = "at-diagram";
    const picture = document.createElement("div");
    picture.className = "at-media";
    // Editing swaps the diagram for its source (see preview.ts).
    const edit = control(t("Edit diagram"), "at-diagram-edit", () => {
      const pos = view.posAtDOM(node);
      const inside = around(view.state, pos).includes("FencedCode");
      const line = view.state.doc.lineAt(pos);
      const body = inside && line.number < view.state.doc.lines ? line.to + 1 : pos;
      view.dispatch({ selection: { anchor: body } });
      view.focus();
    });
    edit.append(glyph("edit", 15));
    node.append(picture, edit);
    void renderMermaid(diagramSource(this.source, view.dom), `atlas-${crypto.randomUUID()}`)
      .then((svg) => {
        if (!svg) throw new Error("unsafe svg");
        picture.innerHTML = svg;
        view.requestMeasure();
      })
      .catch(() => {
        const source = document.createElement("pre");
        source.textContent = this.source;
        picture.textContent = t(
          "Could not render the Mermaid diagram. The source code is shown below.",
        );
        picture.append(source);
        view.requestMeasure();
      });
    return node;
  }
}
