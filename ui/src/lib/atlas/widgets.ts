import { type EditorView, WidgetType } from "@codemirror/view";
import { t } from "../i18n.svelte";
import { workspaceMediaUrl } from "../ide/media-url";
import { renderMermaid } from "../markdown/mermaid";

export class Task extends WidgetType {
  constructor(
    readonly at: number,
    readonly checked: boolean,
  ) {
    super();
  }
  override eq(other: Task) {
    return other.at === this.at && other.checked === this.checked;
  }
  toDOM(view: EditorView) {
    const box = document.createElement("input");
    box.type = "checkbox";
    box.checked = this.checked;
    box.setAttribute("aria-label", t("Done"));
    box.onchange = () =>
      view.dispatch({
        changes: { from: this.at, to: this.at + 1, insert: box.checked ? "x" : " " },
      });
    return box;
  }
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
    const node = document.createElement("div");
    node.className = "at-media";
    const image = document.createElement("img");
    image.alt = this.value;
    const url = URL.canParse(this.value) ? new URL(this.value) : null;
    if (url?.protocol === "https:" || url?.protocol === "http:") image.src = url.href;
    else if (!url) {
      const dir = this.file.slice(0, this.file.lastIndexOf("/") + 1);
      image.src = workspaceMediaUrl(dir + this.value);
    }
    image.onload = () => view.requestMeasure();
    node.append(image);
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
    node.className = "at-media at-diagram";
    // Entering the block swaps the diagram for its source (see preview.ts).
    node.onmousedown = (event) => {
      event.preventDefault();
      view.dispatch({ selection: { anchor: view.posAtDOM(node) } });
      view.focus();
    };
    void renderMermaid(diagramSource(this.source, view.dom), `atlas-${crypto.randomUUID()}`)
      .then((svg) => {
        if (!svg) throw new Error("unsafe svg");
        node.innerHTML = svg;
        view.requestMeasure();
      })
      .catch(() => {
        const source = document.createElement("pre");
        source.textContent = this.source;
        node.textContent = t(
          "Could not render the Mermaid diagram. The source code is shown below.",
        );
        node.append(source);
        view.requestMeasure();
      });
    return node;
  }
}
export class Spacer extends WidgetType {
  constructor(readonly size: number) {
    super();
  }
  override eq(other: Spacer) {
    return other.size === this.size;
  }
  toDOM() {
    const node = document.createElement("span");
    node.style.display = "inline-block";
    node.style.width = `${this.size}ch`;
    return node;
  }
}
