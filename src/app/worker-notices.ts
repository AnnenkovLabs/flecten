import workerNotice from "../../prompts/worker-notice.md" with { type: "text" };
import type { SessionHandle } from "../core/session/handle";
import type { SessionEvent } from "../core/types";
import { WorkerProgressScheduler } from "./worker-progress";

/** Results and watchdog alerts take priority over periodic, coalesced progress. */
export class WorkerNotices {
  readonly pending = new Map<string, string>();
  readonly #progress: WorkerProgressScheduler;
  #timer: ReturnType<typeof setTimeout> | undefined;
  #run: Promise<unknown> | undefined;

  constructor(
    private readonly chat: {
      workerId: string;
      parentId: string;
      talker(): SessionHandle;
      active(): boolean;
      allowed(): boolean;
      canWake(): boolean;
      report(error: unknown): void;
    },
    interval?: number,
  ) {
    this.#progress = new WorkerProgressScheduler(chat.workerId, interval);
  }

  get busy() {
    return this.#timer !== undefined;
  }
  get run() {
    return this.#run;
  }

  start() {
    this.clear();
    this.#progress.start();
  }

  clear() {
    clearTimeout(this.#timer);
    this.#timer = undefined;
    this.#progress.clear();
    this.pending.clear();
  }

  take = () => {
    if (!this.pending.has("result")) {
      const update = this.#progress.takeNotice();
      if (update) this.pending.set("progress", update);
    }
    const text = [...this.pending.values()].join("\n\n");
    this.pending.clear();
    return text ? [{ text: `${workerNotice.trim()}\n\n${text}`, kind: "notice" as const }] : [];
  };

  observe(event: SessionEvent) {
    if (this.#progress.observe(event)) this.#schedule();
  }

  result(text: string) {
    this.clear();
    this.pending.set("result", text);
    this.#schedule();
  }

  alert = (message: string | undefined) => {
    if (!message) return void this.pending.delete("watchdog");
    this.pending.set("watchdog", message);
    this.#schedule();
  };

  onTalkerEnd() {
    this.#progress.markTalkerActivity();
    this.#schedule();
  }

  #wake(prompt: string, restore?: string) {
    this.#run = this.chat
      .talker()
      .send({ type: "run", sessionId: this.chat.parentId, prompt, internal: true });
    void this.#run
      .catch((error: unknown) => {
        if (restore && !this.pending.has("result")) this.pending.set("result", restore);
        this.chat.report(error);
      })
      .finally(() => this.#schedule());
  }

  #schedule() {
    if (!this.chat.allowed() || this.#timer) return;
    if (this.pending.has("watchdog") && !this.chat.canWake()) return;
    if (this.pending.has("result") || this.pending.has("watchdog")) {
      this.#progress.clear(false);
      this.#timer = setTimeout(() => {
        this.#timer = undefined;
        if (this.chat.talker().isBusy() || !this.chat.allowed() || !this.pending.size) return;
        const result = this.pending.get("result");
        const notice = this.take()[0];
        if (notice) this.#wake(notice.text, result);
      }, 0);
      this.#timer.unref?.();
      return;
    }
    const ready = () =>
      this.chat.allowed() &&
      this.chat.active() &&
      this.chat.canWake() &&
      !this.chat.talker().isBusy() &&
      !this.pending.has("result");
    this.#progress.arm(ready, (update) => this.#wake(`${workerNotice.trim()}\n\n${update}`));
  }
}
