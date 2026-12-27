import type { Difficulty } from "../../../../shared/difficulty";
import type { InlineImage } from "../../../../shared/inline-images";
import type { LinesMessageOrigin } from "../../../../shared/lines";
import type { ContextReference } from "../composer/context-types";
import { openComposerDraft } from "../composer/drafts.svelte";
import type { SendMode } from "../composer/types";
import { t } from "../i18n.svelte";
import { preferences } from "../preferences.svelte";
import { rejectInvalidPrompt } from "../prompt-limit";
import type { RunStore } from "../run.svelte";
import { storedReasoning } from "../run-helpers";
import { toast } from "../toast.svelte";
import type { AgentInfo, ReasoningChoice } from "../types";
import { focusComposer } from "../ui-polish";
import { ChatOpening } from "./chat-opening.svelte";
import { dispatchRun, followUp, type Outgoing } from "./chat-send";
import { Checkpoints } from "./checkpoints.svelte";
import { RunControls } from "./controls.svelte";
import { MessageHistory } from "./message-history.svelte";
import { type ModelHost, RunModels } from "./model";
import { serviceRecovery } from "./service-recovery.svelte";
import { refreshesVersions } from "./sessions";
import { TaskCommands } from "./task-commands";
import { type SessionEvent, TaskView } from "./view.svelte";

/**
 * A chat of the project standing beside the main one, with its own view, history and model
 * choice. An id the core does not know is an empty chat; its first message creates it.
 */
export class SideChat implements ModelHost {
  info = $state<AgentInfo | null>(null);
  reasoning = $state<ReasoningChoice>(storedReasoning());
  variant = $state<string | undefined>(undefined);
  difficulty = $state<Difficulty>("standard");
  draft = $state("");
  /** The view holds this chat: read from the core, or started here. */
  loaded = $state(false);
  failed = $state(false);
  /** Its tab is on screen. */
  visible = false;
  readonly opening = new ChatOpening();
  readonly models = new RunModels(this);
  readonly view: TaskView;
  readonly history: MessageHistory;
  readonly controls: RunControls;
  readonly task: TaskCommands;
  readonly checkpoints: Checkpoints;

  constructor(
    private readonly run: RunStore,
    readonly id: string,
  ) {
    this.view = new TaskView({
      checkpointSaved: () => {
        void this.checkpoints.refresh();
        void this.run.checkpoints.refresh();
      },
    });
    this.history = new MessageHistory({
      view: this.view,
      sessionId: this.sessionId,
      connected: () => this.run.connection === "ready",
      modelReady: () => this.models.ready(this.id),
      reasoning: () => this.reasoning,
      difficulty: () => this.difficulty,
      reload: () => this.#open(),
    });
    this.controls = new RunControls(
      this.view,
      this.sessionId,
      () => this.run.connection === "ready",
      () => this.continue(),
    );
    this.task = new TaskCommands(this.view, this.sessionId);
    this.checkpoints = new Checkpoints({
      sessionId: this.sessionId,
      subagentSessions: () => this.view.subagents.sessions,
      ready: () => this.run.connection === "ready" && !this.opening.id,
      onRestored: () => {
        this.view.thread.clearFiles();
        void this.run.checkpoints.refresh();
      },
    });
    this.draft = openComposerDraft(id);
    this.models.adopt(run.models);
  }

  sessionId = (): string => this.id;

  /** A model choice or a first message is about to be made for this chat. */
  ensureSession = (): string => {
    this.models.focus(this.id);
    return this.id;
  };

  get title(): string {
    return this.view.title || this.#stored?.title || "";
  }
  get busy(): boolean {
    return this.view.busy || this.history.changing;
  }
  get sendMode(): SendMode {
    return this.view.isTalker ? "steer" : preferences.followUpBehavior;
  }
  /** The main chat shows this session, so the tab must not edit it a second time. */
  get elsewhere(): boolean {
    return this.run.activeTask === this.id;
  }
  /** Its own events are on screen here, so they need no notice. */
  get inView(): boolean {
    return this.visible && (this.loaded || this.opening.pending);
  }
  get #stored() {
    return this.run.sessions.find((session) => session.id === this.id);
  }

  /** Follows the run store: reads a stored chat, and lets go of one the main chat took. */
  sync(): void {
    if (this.elsewhere) {
      if (this.loaded || this.opening.pending) this.release();
      return;
    }
    if (this.loaded || this.failed || this.opening.pending) return;
    if (this.run.connection === "ready" && this.#stored) void this.#open();
  }

  /** The core came back or dropped this run: read the chat again. */
  reload(): void {
    if (this.loaded || this.failed) void this.#open();
  }

  retry(): void {
    this.failed = false;
    this.sync();
  }

  /** Empties the view and keeps the draft; the run goes on in the core. */
  release(): void {
    this.opening.cancel();
    this.loaded = false;
    this.failed = false;
    this.history.set([]);
    this.view.reset();
    this.checkpoints.reset();
    this.draft = openComposerDraft(this.id);
  }

  dispose(): void {
    this.opening.cancel();
    this.controls.dispose();
  }

  receive(event: SessionEvent): void {
    if (event.type === "model.selected") this.models.selected(event);
    if (this.opening.hold(event) || !this.loaded) return;
    if (refreshesVersions(event)) void this.history.refresh();
    this.view.apply(event);
  }

  submit(
    text: string,
    mode: SendMode = this.sendMode,
    attachments: string[] = [],
    contexts: ContextReference[] = [],
    inlineImages: InlineImage[] = [],
    origin?: LinesMessageOrigin,
    voiceShare?: number,
  ): boolean {
    if (text.trim().length === 0 && attachments.length === 0) return false;
    if (this.#blocked || this.elsewhere || this.history.changing) return false;
    if (this.view.questions.takeFeedback(text, attachments.length)) return true;
    const message = { text, attachments, contexts, inlineImages, origin, voiceShare };
    if (!this.view.busy) return this.#start(message, false);
    if (rejectInvalidPrompt(text, inlineImages)) return false;
    followUp(this.view, this.sessionId, mode, message);
    return true;
  }

  continue = (): boolean =>
    this.#start({ text: "/continue", attachments: [], contexts: [], inlineImages: [] }, true);

  stop = (): void => this.controls.stop();

  repeat(prompt?: string): void {
    const text = prompt ?? this.view.lastPrompt;
    if (text && !this.view.busy)
      this.#start({ text, attachments: [], contexts: [], inlineImages: [] }, false);
  }

  compact(focus?: string): void {
    if (this.loaded) void this.task.compact(focus);
    else toast.show(t("The chat is still short"));
  }

  setModel = (provider: string, model: string): Promise<void> =>
    this.models.choose(provider, model);
  setReasoning = (value: ReasoningChoice): void => {
    void this.models.reasoning(value);
  };
  setVariant = (value: string | undefined): Promise<void> => {
    this.ensureSession();
    return this.models.variant(value);
  };
  setDifficulty = (value: Difficulty): void => this.models.difficulty(value);

  get #blocked(): boolean {
    return Boolean(serviceRecovery.blocked || this.run.front.away || this.run.migration.snapshot);
  }

  #start(message: Outgoing, continuation: boolean): boolean {
    if (this.#blocked || this.busy || this.elsewhere || this.opening.pending) return false;
    // A stored chat is read before anything is added to it.
    if (!this.loaded && this.#stored) return false;
    if (rejectInvalidPrompt(message.text, message.inlineImages)) return false;
    this.ensureSession();
    this.loaded = true;
    this.run.started(this.id, continuation ? "" : message.text, message.inlineImages);
    const project = this.run.projectRevision();
    const sent = dispatchRun({
      ...message,
      view: this.view,
      models: this.models,
      sessionId: this.id,
      current: () => project === this.run.projectRevision(),
      continuation,
      background: true,
    });
    if (sent) focusComposer(this.id);
    return sent;
  }

  async #open(): Promise<void> {
    this.failed = false;
    const read = await this.opening.read(this.id, {
      view: this.view,
      history: this.history,
      models: this.models,
      show: () => {
        this.view.reset(this.#stored?.title ?? "");
        this.models.focus(this.id);
        this.loaded = true;
        void this.checkpoints.refresh();
      },
      shown: () => this.loaded,
    });
    if (read === "failed") this.failed = true;
  }
}
