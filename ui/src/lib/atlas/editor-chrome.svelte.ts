// What the bar above a page and the page itself tell each other.
import type { EditorState } from "@codemirror/state";
import type { EditorView } from "@codemirror/view";
import type { SlashHost } from "./editor-slash";

/** The open text editor, as the toolbar sees it. */
export class EditorTools {
  #revision = $state(0);
  // Only ever written: `touch` also runs inside effects that must not depend on it.
  #updates = 0;
  /** The link field is open. */
  linking = $state(false);
  /** The caret is in a table cell, where the block tools do not reach. */
  cell = $state(false);
  constructor(
    readonly view: EditorView,
    readonly host: SlashHost,
  ) {}
  touch() {
    this.#revision = ++this.#updates;
  }
  get state(): EditorState {
    void this.#revision;
    return this.view.state;
  }
}

export class PageChrome {
  /** Set while a page takes formatting: not on a canvas, not while a suggestion is reviewed. */
  tools = $state.raw<EditorTools>();
  /** The big title has scrolled out of sight. */
  titleAway = $state(false);
  /** Opens the "add a property" menu; set while a page shows its properties. */
  addProperty = $state.raw<(anchor: HTMLElement) => void>();
}
