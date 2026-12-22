import type { AtlasDocument, AtlasProposal } from "../../../../shared/atlas";
import { type AtlasSpace, api, atServer, conflict } from "./api";
import { properties, setField, splitPage } from "./frontmatter";

export class DocumentBuffer {
  disk: AtlasDocument;
  text = $state("");
  theirs = $state.raw<AtlasDocument>();
  proposals = $state.raw<AtlasProposal[]>([]);
  review = $state.raw<AtlasProposal>();
  draft = $state<string>();
  error = $state("");
  page = $derived(splitPage(this.text));
  meta = $derived.by(() => properties(this.page.header, this.title));
  dirty = $derived.by(() => this.text !== this.disk.text);
  #timer?: ReturnType<typeof setTimeout>;
  #saving: Promise<void> | undefined;
  #load = 0;
  #related: ReturnType<typeof setTimeout> | undefined;
  readonly location: { space: AtlasSpace; path: string };
  constructor(
    doc: AtlasDocument,
    readonly title: string,
    readonly refresh: () => void,
    space: AtlasSpace = doc.space,
  ) {
    this.disk = $state.raw(doc);
    this.text = doc.text;
    this.location = { space, path: doc.path };
  }
  dispose() {
    clearTimeout(this.#timer);
    clearTimeout(this.#related);
    this.#load++;
  }
  /** Another page changed: the text stays, backlinks and proposals follow at most once a second. */
  touched() {
    this.#related ??= setTimeout(() => {
      this.#related = undefined;
      void this.#refreshRelated();
    }, 1000);
  }
  async #refreshRelated() {
    const generation = this.#load;
    try {
      const { backlinks, outdated } = await api("atlas.read", this.location);
      if (generation !== this.#load) return;
      this.disk = { ...this.disk, backlinks, outdated };
      await this.suggestions();
    } catch (error) {
      this.error = String(error);
    }
  }
  edit(text: string) {
    this.text = text;
    clearTimeout(this.#timer);
    if (!this.theirs && this.dirty) this.#timer = setTimeout(() => void this.flush(), 800);
  }
  field(key: string, value: string | string[]) {
    this.edit(setField(this.text, this.title, key, value));
  }
  async flush(): Promise<boolean> {
    clearTimeout(this.#timer);
    if (this.#saving) await this.#saving;
    if (this.theirs) return false;
    if (!this.dirty) return true;
    this.#saving = this.#write().finally(() => {
      this.#saving = undefined;
    });
    await this.#saving;
    return !this.dirty;
  }
  async #write() {
    const text = this.text;
    try {
      this.error = "";
      const { revision } = await api("atlas.write", {
        ...this.location,
        text,
        expectedRevision: this.disk.revision,
      });
      this.#load++;
      this.disk = { ...this.disk, revision, text };
      this.refresh();
    } catch (error) {
      if (conflict(error)) await this.reload(true);
      else this.error = String(error);
    }
  }
  async reload(force = false) {
    const generation = ++this.#load;
    try {
      if (!force) await this.#saving;
      const doc = await api("atlas.read", this.location);
      if (generation !== this.#load) return;
      if (force || (doc.revision !== this.disk.revision && this.dirty)) {
        clearTimeout(this.#timer);
        this.theirs = doc;
      } else {
        if (!this.dirty) this.text = doc.text;
        this.disk = doc;
      }
      await this.suggestions();
    } catch (error) {
      this.error = String(error);
    }
  }
  resolve(keep: boolean) {
    if (!this.theirs) return;
    this.disk = this.theirs;
    this.theirs = undefined;
    if (keep) void this.flush();
    else this.text = this.disk.text;
  }
  async suggestions() {
    try {
      this.proposals = (await api("atlas.proposals.list", this.location)).proposals;
    } catch (error) {
      this.error = String(error);
    }
  }
  async decide(accept: boolean) {
    if (!this.review || !(await this.flush())) return;
    try {
      const id = this.review.id;
      const at = atServer(this.location.space);
      if (accept)
        await api("atlas.proposals.accept", {
          id,
          ...at,
          ...(this.draft !== undefined ? { text: this.draft } : {}),
        });
      else await api("atlas.proposals.reject", { id, ...at });
      this.review = undefined;
      this.draft = undefined;
      await this.reload();
      this.refresh();
    } catch (error) {
      this.error = String(error);
      if (conflict(error)) await this.reload();
    }
  }
}
