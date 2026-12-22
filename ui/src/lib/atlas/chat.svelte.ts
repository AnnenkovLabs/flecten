import type { ContextReference } from "../composer/context-types";
import { composerDrafts, setComposerTask } from "../composer/drafts.svelte";
import { t } from "../i18n.svelte";
import type { RunStore } from "../run.svelte";
import { focusComposer } from "../ui-polish";
import { api } from "./api";
import type { DocumentBuffer } from "./document.svelte";

export class AtlasChat {
  #links = new Map<string, DocumentBuffer>();
  pending = $state.raw<{ task: string; doc: DocumentBuffer; reference: ContextReference }>();
  constructor(
    private run: RunStore,
    private show: (id?: string) => void,
    private fail: (error: unknown) => void,
  ) {}
  async begin(doc: DocumentBuffer, root: string, selection?: string) {
    if (!(await doc.flush())) return;
    this.run.newTask();
    setComposerTask(crypto.randomUUID());
    this.run.ensureSession();
    this.show();
    const title = doc.meta.title;
    if (selection) {
      this.pending = {
        task: composerDrafts.task,
        doc,
        reference: {
          kind: "selection",
          label: title,
          text: selection,
          source: `${root}/${doc.location.path}`,
        },
      };
      focusComposer();
    } else if (
      this.run.start(
        t("Update [[{0}]] so it matches the current code in: {1}", [
          title,
          (doc.meta.sources ?? doc.disk.outdated).join(", "),
        ]),
      )
    ) {
      this.link(doc);
    }
  }
  link(doc: DocumentBuffer) {
    const sessionId = this.run.sessionId();
    if (sessionId) this.#links.set(sessionId, doc);
    this.pending = undefined;
  }
  started(sessionId: string) {
    const doc = this.#links.get(sessionId);
    if (!doc) return;
    this.#links.delete(sessionId);
    void api("atlas.link", { ...doc.location, sessionId }).catch(this.fail);
  }
  reset() {
    this.pending = undefined;
    this.#links.clear();
  }
  async open(id: string, resume = false) {
    this.show();
    await this.run.selectTask(id);
    if (resume && this.run.sessionId() === id) this.run.continue();
  }
}
