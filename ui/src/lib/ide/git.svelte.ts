import { z } from "zod";
import { requestAgent } from "../desktop";
import { t } from "../i18n.svelte";

const Entry = z.object({
  path: z.string(),
  original: z.string().optional(),
  index: z.string(),
  worktree: z.string(),
});
const Status = z.object({
  branch: z.string(),
  repository: z.boolean(),
  entries: z.array(Entry),
  truncated: z.boolean().default(false),
});
const Diff = z.object({
  path: z.string(),
  text: z.string(),
  staged: z.boolean(),
  truncated: z.boolean().default(false),
});
export class IdeGit {
  status = $state<z.infer<typeof Status> | null>(null);
  diff = $state<z.infer<typeof Diff> | null>(null);
  busy = $state(false);
  error = $state<string | null>(null);
  message = $state("");
  #ticket = 0;
  #diffRequest = 0;
  /** Files changed while a request was running. */
  #stale = false;
  async refresh(): Promise<void> {
    await this.#request({ action: "status" });
  }
  /** Files changed: the status on screen and an open diff follow. */
  async reload(): Promise<void> {
    if (!this.status) return;
    if (this.busy) {
      this.#stale = true;
      return;
    }
    await this.refresh();
    const shown = this.diff;
    if (!shown) return;
    const listed = this.status?.entries.some((entry) => entry.path === shown.path);
    if (listed) await this.show(shown.path, shown.staged);
    else this.diff = null;
  }
  async change(action: "stage" | "unstage", path: string): Promise<void> {
    await this.#request({ action, path });
  }
  async commit(): Promise<void> {
    if (await this.#request({ action: "commit", message: this.message })) this.message = "";
  }
  async show(path: string, staged: boolean): Promise<void> {
    const ticket = this.#ticket;
    const request = ++this.#diffRequest;
    this.error = null;
    try {
      const response = await requestAgent({ type: "files.git", action: "diff", path, staged });
      const diff = Diff.parse(response.git);
      if (ticket === this.#ticket && request === this.#diffRequest) this.diff = diff;
    } catch (error) {
      if (ticket === this.#ticket && request === this.#diffRequest) this.error = String(error);
    }
  }
  reset(): void {
    this.#ticket += 1;
    this.busy = false;
    this.#stale = false;
    this.status = null;
    this.diff = null;
    this.error = null;
    this.message = "";
  }
  async #request(
    command:
      | { action: "status" }
      | { action: "stage" | "unstage"; path: string }
      | { action: "commit"; message: string },
  ): Promise<boolean> {
    if (this.busy) return false;
    const ticket = this.#ticket;
    this.busy = true;
    this.error = null;
    try {
      // A commit runs the hooks of the project.
      const limit = command.action === "commit" ? 11 * 60_000 : 20_000;
      const response = await requestAgent({ type: "files.git", ...command }, limit);
      if (ticket !== this.#ticket) return false;
      this.status = Status.parse(response.git);
      return true;
    } catch (error) {
      if (ticket === this.#ticket)
        this.error = t("Git: {0}. Fix the issue and refresh the list.", [String(error)]);
      return false;
    } finally {
      if (ticket === this.#ticket) {
        this.busy = false;
        if (this.#stale) {
          this.#stale = false;
          void this.reload();
        }
      }
    }
  }
}
