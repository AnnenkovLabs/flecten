import type { McpCatalog, McpDraft, McpFound } from "../../../../shared/mcp";
import { t } from "../i18n.svelte";
import { extensions } from "../settings/extensions.svelte";
import { type Place, place } from "./place";

const message = (error: unknown): string =>
  error instanceof Error ? error.message : String(error);

/** Everything behind "Add a server": the field, what it recognized or found, and the chosen draft. */
class AddState {
  text = $state("");
  /** What the pasted text or the extension file turned out to be. */
  drafts = $state<McpDraft[]>([]);
  results = $state<McpCatalog | null>(null);
  popular = $state<McpCatalog | null>(null);
  found = $state<McpFound>([]);
  searching = $state(false);
  error = $state("");
  /** A catalog entry that was opened; `connect` means the click was already the consent. */
  picked = $state<{ draft: McpDraft; connect: boolean; place: Place } | null>(null);
  /** Servers that still need a value or a program; they are reviewed one after another. */
  queue = $state.raw<McpDraft[]>([]);
  step = $state(0);
  /** The program a queued server was imported from. */
  #app: McpFound[number]["app"] | undefined;
  #turn = 0;
  #timer: ReturnType<typeof setTimeout> | undefined;
  #file: string | undefined;

  reset(): void {
    this.setText("");
    this.found = [];
  }

  setText(text: string): void {
    clearTimeout(this.#timer);
    const turn = ++this.#turn;
    const query = text.trim();
    this.text = text;
    this.picked = null;
    this.review([]);
    this.#file = undefined;
    this.error = "";
    this.searching = Boolean(query);
    if (query) this.#timer = setTimeout(() => void this.#detect(query, turn), 150);
    else this.#clear();
  }

  #clear(): void {
    this.drafts = [];
    this.results = null;
    this.searching = false;
  }

  /** Answers to older input are dropped. */
  async #detect(query: string, turn: number): Promise<void> {
    const started = Date.now();
    try {
      const { mcpDrafts = [] } = await extensions.mcpRequest({ type: "mcp.detect", text: query });
      if (turn !== this.#turn) return;
      if (mcpDrafts.length || query.length < 2) {
        this.#clear();
        this.drafts = mcpDrafts;
        return;
      }
      this.#timer = setTimeout(
        () => void this.#search(query, turn),
        Math.max(0, 150 - (Date.now() - started)),
      );
    } catch (error) {
      if (turn === this.#turn) this.#fail(error);
    }
  }

  async #search(query: string, turn: number): Promise<void> {
    try {
      const { mcpCatalog } = await extensions.mcpRequest({ type: "mcp.search", query }, 60_000);
      if (turn !== this.#turn) return;
      this.drafts = [];
      this.results = mcpCatalog ?? null;
      this.searching = false;
    } catch (error) {
      if (turn === this.#turn) this.#fail(error);
    }
  }

  #fail(error: unknown): void {
    this.#clear();
    this.error = message(error);
  }

  retry(): void {
    this.setText(this.text);
  }

  async openFile(path: string): Promise<void> {
    this.setText("");
    const turn = this.#turn;
    try {
      const { mcpDrafts = [] } = await extensions.mcpRequest({ type: "mcp.detect", path }, 120_000);
      if (turn !== this.#turn) return;
      this.#file = path;
      this.drafts = mcpDrafts;
      if (!mcpDrafts.length) this.error = t("Could not read this extension file.");
    } catch (error) {
      if (turn === this.#turn) this.error = message(error);
    }
  }

  async loadHome(): Promise<void> {
    try {
      const [catalog, found] = await Promise.all([
        extensions.mcpRequest({ type: "mcp.search", query: "" }),
        extensions.mcpRequest({ type: "mcp.found" }),
      ]);
      this.popular = catalog.mcpCatalog ?? null;
      this.found = found.mcpFound ?? [];
    } catch (error) {
      this.error = message(error);
    }
  }

  review(drafts: McpDraft[], app?: McpFound[number]["app"]): void {
    this.queue = drafts;
    this.step = 0;
    this.#app = app;
  }

  pick(draft: McpDraft, connect: boolean): void {
    this.picked = { draft, connect, place: place() };
  }

  /** Asks again where a draft came from, after its program was installed. */
  async recheck(draft: McpDraft): Promise<void> {
    const source: Parameters<typeof extensions.mcpRequest>[0] = this.#app
      ? { type: "mcp.import", app: this.#app, ids: [draft.id] }
      : this.picked
        ? { type: "mcp.search", query: draft.name }
        : this.#file
          ? { type: "mcp.detect", path: this.#file }
          : { type: "mcp.detect", text: this.text.trim() };
    try {
      const response = await extensions.mcpRequest(source, 60_000);
      const fresh = (response.mcpDrafts ?? response.mcpCatalog?.entries)?.find(
        (entry) => entry.id === draft.id,
      );
      if (!fresh) return;
      const update = (list: McpDraft[]) =>
        list.map((entry) => (entry.id === draft.id ? fresh : entry));
      if (this.picked) this.picked.draft = fresh;
      this.drafts = update(this.drafts);
      this.queue = update(this.queue);
    } catch (error) {
      this.error = message(error);
    }
  }
}

export const add = new AddState();
