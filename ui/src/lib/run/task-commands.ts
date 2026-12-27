import type { CompactReply } from "../../../../shared/compaction";
import type { QuestionAnswer } from "../../../../shared/question";
import type { ChatPost } from "../../../../shared/subagents";
import type { SummaryInteraction } from "../../../../shared/summary-interaction";
import type { AgentEvent } from "../agent-protocol";
import { requestAgent, sendAgent } from "../desktop";
import { t } from "../i18n.svelte";
import { toast } from "../toast.svelte";
import type { ApprovalChoice } from "./intents";
import type { TaskView } from "./view.svelte";

type Response = Extract<AgentEvent, { type: "response" }> & CompactReply;

function message(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

/**
 * Requests about the task on screen: its queue, approvals, a running call, background jobs
 * and compaction. Each one names the session, so it reaches this task while others run.
 */
export class TaskCommands {
  readonly #view: TaskView;
  readonly #sessionId: () => string | null;

  constructor(view: TaskView, sessionId: () => string | null) {
    this.#view = view;
    this.#sessionId = sessionId;
  }

  summaryInteraction = (
    taskId: string,
    summaryId: string,
    interaction: SummaryInteraction,
  ): void => {
    if (taskId !== this.#sessionId()) return;
    sendAgent({ type: "summary.interaction", sessionId: taskId, summaryId, interaction });
  };

  postMessage = async (message: ChatPost): Promise<void> => {
    const sessionId = this.#sessionId();
    if (!sessionId) throw new Error(t("Chat unavailable"));
    await requestAgent({ type: "subagent.message", sessionId, message }, 10_000);
  };

  async stopSubagent(id: string): Promise<void> {
    const item = this.#view.subagents.items.find((item) => item.id === id);
    if (item) item.stopping = true;
    try {
      const response = await requestAgent({ type: "subagent.stop", ...this.#routed(), id });
      if (
        item &&
        !(
          response.result &&
          typeof response.result === "object" &&
          "stopped" in response.result &&
          response.result.stopped === true
        )
      )
        item.stopping = false;
    } catch (error) {
      if (item) item.stopping = false;
      toast.error(message(error));
    }
  }

  /** `null` keeps the message from going out while it is rewritten; the result then lets it go. */
  editQueued(id: string, text: string | null): unknown {
    return text === null ? this.#holdQueued(id) : this.#saveQueued(id, text);
  }

  #holdQueued(id: string): () => void {
    // The release goes to the chat that was asked to hold, whatever is on screen by then.
    const routed = this.#routed();
    const hold = (held: boolean) =>
      requestAgent({ type: "queue.hold", ...routed, id, held }, 10_000);
    void hold(true).catch((error: unknown) => toast.error(message(error)));
    return () => void hold(false).catch(() => undefined);
  }

  async #saveQueued(id: string, text: string): Promise<void> {
    if (text.trim().length === 0) return;
    const current = this.#currentView();
    try {
      const response = await requestAgent(
        { type: "queue.edit", ...this.#routed(), id, text },
        10_000,
      );
      if (current()) this.#view.attach(response.state);
    } catch (error) {
      toast.error(message(error));
    }
  }

  async removeQueued(id: string): Promise<void> {
    const current = this.#currentView();
    try {
      const response = await requestAgent({ type: "queue.remove", ...this.#routed(), id }, 10_000);
      if (current()) this.#view.attach(response.state);
    } catch (error) {
      toast.error(message(error));
    }
  }

  async sendQueued(id: string): Promise<void> {
    const current = this.#currentView();
    try {
      const response = await requestAgent({ type: "queue.send", ...this.#routed(), id }, 10_000);
      if (current()) this.#view.attach(response.state);
    } catch (error) {
      toast.error(message(error));
    }
  }

  async respondApproval(
    sessionId: string,
    id: string,
    choice: ApprovalChoice,
    feedback?: string,
  ): Promise<void> {
    const current = this.#currentView();
    const item = this.#view.thread.items.find(
      (entry) => entry.kind === "approval" && entry.approval.id === id,
    );
    if (item?.kind !== "approval" || item.resolving || item.state !== "pending") return;
    item.resolving = true;
    item.error = "";
    try {
      const response = await requestAgent(
        {
          type: "approval.respond",
          sessionId,
          id,
          decision: choice,
          ...(feedback !== undefined ? { feedback } : {}),
        },
        10_000,
      );
      if (sessionId !== this.#sessionId() || !current()) return;
      if (response.approval && item.state === "pending")
        this.#view.thread.resolveApproval(response.approval.id, response.approval.choice, "user");
      this.#view.attach(response.state);
    } catch (error) {
      item.error = message(error);
      toast.error(message(error));
    } finally {
      item.resolving = false;
    }
  }

  async respondQuestion(
    sessionId: string,
    id: string,
    answers: QuestionAnswer[],
    note?: string,
  ): Promise<void> {
    const current = this.#currentView();
    const item = this.#view.questions.items.find((entry) => entry.id === id);
    if (!item || item.resolving) return;
    item.resolving = true;
    item.error = "";
    try {
      const response = await requestAgent(
        {
          type: "question.respond",
          sessionId,
          id,
          answers,
          ...(note !== undefined ? { note } : {}),
        },
        10_000,
      );
      if (sessionId !== this.#sessionId() || !current()) return;
      this.#view.questions.resolve(id);
      this.#view.attach(response.state);
    } catch (error) {
      item.error = message(error);
      toast.error(message(error));
    } finally {
      item.resolving = false;
    }
  }

  async dismissQuestion(sessionId: string, id: string, note?: string): Promise<void> {
    const current = this.#currentView();
    const item = this.#view.questions.items.find((entry) => entry.id === id);
    if (!item || item.resolving) return;
    item.resolving = true;
    item.error = "";
    try {
      const response = await requestAgent(
        {
          type: "question.dismiss",
          sessionId,
          id,
          ...(note !== undefined ? { note } : {}),
        },
        10_000,
      );
      if (sessionId !== this.#sessionId() || !current()) return;
      this.#view.questions.resolve(id);
      this.#view.attach(response.state);
    } catch (error) {
      item.error = message(error);
      toast.error(message(error));
    } finally {
      item.resolving = false;
    }
  }

  async cancelTool(callId: string): Promise<void> {
    try {
      await requestAgent({ type: "tool.cancel", ...this.#routed(), callId }, 10_000);
    } catch (error) {
      toast.error(message(error));
    }
  }

  async stopJob(id: string): Promise<void> {
    const current = this.#currentView();
    try {
      const response = await requestAgent<Response>(
        { type: "jobs.stop", ...this.#routed(), id },
        15_000,
      );
      if (current() && response.job) this.#view.upsertJob(response.job);
    } catch (error) {
      toast.error(message(error));
    }
  }

  /** The thread row shows progress and failures; only "nothing to do" needs an answer here. */
  async compact(focus?: string): Promise<void> {
    if (!this.#sessionId()) return void toast.show(t("The chat is still short"));
    const current = this.#currentView();
    try {
      const response = await requestAgent<Response>(
        { type: "context.compact", ...this.#routed(), ...(focus ? { focus } : {}) },
        900_000,
      );
      if (!current() || response.compacted || response.scheduled || response.running) return;
      if (!response.reason || response.reason === "nothing_to_compact")
        toast.show(t("The chat is still short"));
    } catch (error) {
      toast.error(message(error));
    }
  }

  /** `check` asks whether there is anything to compact; `cancel` drops a waiting request. */
  async controlCompaction(action: "check" | "cancel"): Promise<void> {
    if (action === "check") await this.#checkCompaction();
    else await this.#cancelCompaction();
  }

  async #checkCompaction(): Promise<void> {
    if (!this.#sessionId()) return;
    const current = this.#currentView();
    try {
      const response = await requestAgent<Response>(
        { type: "context.compact", ...this.#routed(), action: "check" },
        10_000,
      );
      if (current()) this.#view.thread.compactions.compactable = response.compactable !== false;
    } catch {
      // Unknown stays allowed: compacting answers with the reason itself.
    }
  }

  async #cancelCompaction(): Promise<void> {
    try {
      await requestAgent<Response>(
        { type: "context.compact", ...this.#routed(), action: "cancel" },
        10_000,
      );
    } catch (error) {
      toast.error(message(error));
    }
  }

  #currentView(): () => boolean {
    const sessionId = this.#sessionId();
    const generation = this.#view.generation;
    return () => sessionId === this.#sessionId() && generation === this.#view.generation;
  }

  #routed(): { sessionId?: string } {
    const sessionId = this.#sessionId();
    return sessionId ? { sessionId } : {};
  }
}
