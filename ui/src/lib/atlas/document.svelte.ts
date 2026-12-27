import type { AtlasDocument, AtlasProposal } from "../../../../shared/atlas";
import { t } from "../i18n.svelte";
import { toast } from "../toast.svelte";
import { type AtlasSpace, api, atServer, failed } from "./api";
import { properties, setField, splitPage } from "./frontmatter";
import { safeName } from "./tree";

const named = (path: string, mark: string) => {
  const dot = path.lastIndexOf(".");
  return `${path.slice(0, dot)} ${mark}${path.slice(dot)}`;
};
/** Writes a new file that takes nobody's name: `stem.ext`, then `stem 2.ext`, and so on. */
async function writeNew(space: AtlasSpace, path: string, text: string) {
  const dot = path.lastIndexOf(".");
  for (let index = 1; ; index++) {
    const free = index === 1 ? path : `${path.slice(0, dot)} ${index}${path.slice(dot)}`;
    try {
      const written = await api("atlas.write", {
        space,
        path: free,
        text,
        expectedRevision: null,
      });
      return { path: free, revision: written.revision };
    } catch (error) {
      if (!failed(error, "exists")) throw error;
    }
  }
}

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
  /** A draft: nothing is on disk until the first edit claims a file name. */
  fresh = $state(false);
  saving = $state(false);
  location: { space: AtlasSpace; path: string };
  moving = false;
  #serial: Promise<unknown> = Promise.resolve();
  #timer?: ReturnType<typeof setTimeout>;
  #saving: Promise<void> | undefined;
  #load = 0;
  #related: ReturnType<typeof setTimeout> | undefined;
  constructor(
    doc: AtlasDocument,
    readonly title: string,
    readonly refresh: () => void,
    space: AtlasSpace = doc.space,
    private claim?: (title: string, taken: string[]) => string,
  ) {
    this.disk = $state.raw(doc);
    this.text = doc.text;
    this.fresh = !!claim;
    this.location = $state.raw({ space, path: claim ? "" : doc.path });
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
    if (this.fresh) return;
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
  #queue<T>(task: () => Promise<T>) {
    const run = this.#serial.then(task);
    this.#serial = run.catch(() => {});
    return run;
  }
  /** `create` writes a draft that has no edit yet, for a page that needs the file to exist. */
  async flush(create = false): Promise<boolean> {
    clearTimeout(this.#timer);
    await this.#serial;
    return this.#save(create);
  }
  async #save(create = false): Promise<boolean> {
    clearTimeout(this.#timer);
    while (this.#saving) await this.#saving;
    if (this.theirs) return false;
    if (!this.dirty && !(create && this.fresh)) return true;
    this.#saving = this.#write().finally(() => {
      this.#saving = undefined;
    });
    await this.#saving;
    return !this.dirty && !(create && this.fresh);
  }
  async #write() {
    const text = this.text;
    this.saving = true;
    try {
      this.error = "";
      const { space } = this.location;
      let { path } = this.location;
      const taken: string[] = [];
      let revision = "";
      while (!revision) {
        if (this.fresh && this.claim) path = this.claim(this.meta.title, taken);
        try {
          ({ revision } = await api("atlas.write", {
            space,
            path,
            text,
            expectedRevision: this.fresh ? null : this.disk.revision,
          }));
        } catch (error) {
          // Someone took the name since the tree was read; a fixed name comes back and fails.
          if (!this.fresh || !failed(error, "exists") || taken.includes(path)) throw error;
          taken.push(path);
        }
      }
      this.#load++;
      this.fresh = false;
      this.location = { space, path };
      this.disk = { ...this.disk, path, revision, text };
      this.refresh();
    } catch (error) {
      if (!this.fresh && failed(error, "conflict")) await this.reload(true);
      else this.error = String(error);
    } finally {
      this.saving = false;
    }
  }
  /** Moves the file under the open buffer: pending edits go first, none are written meanwhile. */
  async #follow(move: () => Promise<string>) {
    if (!(await this.#save())) return false;
    this.moving = true;
    try {
      this.location = { space: this.location.space, path: await move() };
    } finally {
      this.moving = false;
    }
    await this.reload();
    return true;
  }
  relocate(move: () => Promise<string>) {
    return this.#queue(() => this.#follow(move));
  }
  /**
   * Writes a new title. `place` names the file it should have; the move goes first because it
   * rewrites links by the old title.
   */
  rename(title: string, place: (path: string, old: string) => string) {
    return this.#queue(async () => {
      if (title === this.meta.title) return;
      let moved: { from: string; to: string } | undefined;
      if (!this.fresh) {
        if (!(await this.#save())) return;
        const { space, path: from } = this.location;
        const to = place(from, this.meta.title);
        // A change of letter case is the same file on macOS and Windows: the title alone changes.
        if (to.toLowerCase() !== from.toLowerCase()) {
          try {
            await this.#follow(async () => {
              await api("atlas.move", { space, from, to });
              return to;
            });
            moved = { from, to };
          } catch (error) {
            this.error = String(error);
          }
        }
      }
      this.field("title", title);
      await this.#save();
      return moved;
    });
  }
  async reload(force = false) {
    if (this.fresh) return;
    const generation = ++this.#load;
    const at = this.location;
    try {
      if (!force) await this.#saving;
      const doc = await api("atlas.read", at);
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
      // Typed text must not stay in a buffer that can never be saved. Only a refused write sets
      // it aside; a file seen gone is written first, which is refused.
      if (at !== this.location) return;
      if (force && this.dirty) await this.#setAside();
      else if (this.dirty && failed(error, "not_found")) await this.#save();
      else this.error = String(error);
    }
  }
  /** The file under the buffer is gone or damaged: the text goes on in a new file beside it. */
  async #setAside() {
    const { space, path } = this.location;
    const text = this.text;
    try {
      const copy = await writeNew(space, named(path, "unsaved"), text);
      this.location = { space, path: copy.path };
      this.disk = { ...this.disk, ...copy, text };
      this.theirs = undefined;
      toast.show(t("This file could not be saved. Your text is now in {0}", [copy.path]));
      this.refresh();
    } catch (error) {
      this.error = String(error);
    }
  }
  /** The version not chosen goes to the trash, from where it can be restored. */
  resolve(keep: boolean) {
    return this.#queue(async () => {
      const theirs = this.theirs;
      if (!theirs) return;
      const dropped = keep ? theirs.text : this.text;
      try {
        if (theirs.text !== this.text) {
          const { space, path } = this.location;
          const copy = await writeNew(space, named(path, "conflict"), dropped);
          await api("atlas.delete", { space, path: copy.path });
          toast.show(t("The other version is in the trash"));
        }
      } catch (error) {
        // Nothing is chosen until the other side is safe.
        this.error = String(error);
        return;
      }
      this.disk = theirs;
      this.theirs = undefined;
      if (keep) void this.#save();
      else this.text = theirs.text;
    });
  }
  /**
   * The project under this buffer is gone: what has not reached the disk goes where it still can.
   * True when that is a new personal page.
   */
  async rescue(): Promise<boolean> {
    const { space, path } = this.location;
    if (space !== "project" && !this.theirs && (await this.flush())) return false;
    const name = path.slice(path.lastIndexOf("/") + 1) || `${safeName(this.meta.title)}.md`;
    await writeNew("personal", named(name, "unsaved"), this.text);
    return true;
  }
  async suggestions() {
    if (this.fresh) return;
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
      if (failed(error, "conflict")) await this.reload();
    }
  }
}
