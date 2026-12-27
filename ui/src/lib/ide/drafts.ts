import { z } from "zod";
import { requestAgent } from "../desktop";
import { type IdeDocument, isDirty } from "../ide-document";

const Draft = z.object({ path: z.string(), text: z.string(), hash: z.string() });
export type IdeDraft = z.infer<typeof Draft>;

/** At most this much typing is lost when the window dies. */
const DELAY_MS = 1000;

/** Keeps the unsaved text of documents with the core, so that it outlives the window. */
export class IdeDrafts {
  #timers = new Map<string, ReturnType<typeof setTimeout>>();
  /** Paths that have a draft on disk, or one on its way there. */
  #kept = new Set<string>();
  /** One write after another: a removal must not be overtaken by an older draft. */
  #queue: Promise<unknown> = Promise.resolve();

  async list(): Promise<IdeDraft[]> {
    const response = await requestAgent({ type: "files.drafts" }, 15_000);
    const drafts = z.array(Draft).parse(response.drafts);
    for (const draft of drafts) this.#kept.add(draft.path);
    return drafts;
  }

  /** Call after every change of a document: keeps its draft, or removes one that is out of date. */
  track(document: IdeDocument): void {
    if (!isDirty(document)) {
      this.drop(document.path);
      return;
    }
    const { path } = document;
    if (this.#timers.has(path)) return;
    const write = () => {
      this.#timers.delete(path);
      const hash = document.file?.hash;
      if (!hash || !isDirty(document)) return;
      this.#kept.add(path);
      this.#send({ path, text: document.text, hash });
    };
    this.#timers.set(path, setTimeout(write, DELAY_MS));
  }

  drop(path: string): void {
    clearTimeout(this.#timers.get(path));
    this.#timers.delete(path);
    if (this.#kept.delete(path)) this.#send({ path });
  }

  /** The window goes and the person gave the changes up: there is no time to queue. */
  discard(paths: readonly string[]): void {
    for (const path of paths) {
      void requestAgent({ type: "files.draft", path }).catch(() => {});
    }
  }

  /** The documents are gone with their folder; what is on disk there stays for the next visit. */
  reset(): void {
    for (const timer of this.#timers.values()) clearTimeout(timer);
    this.#timers.clear();
    this.#kept.clear();
  }

  #send(draft: { path: string; text?: string; hash?: string }): void {
    // A failed write is made again by the next change; saving reports its own errors.
    this.#queue = this.#queue
      .then(() => requestAgent({ type: "files.draft", ...draft }, 15_000))
      .catch(() => {});
  }
}
