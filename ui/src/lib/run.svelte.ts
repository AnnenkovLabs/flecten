import type { Difficulty } from "../../../shared/difficulty";
import type { InlineImage } from "../../../shared/inline-images";
import type { CustomCommandInfo } from "./agent-types";
import { contextMentions } from "./composer/context-mentions";
import type { ContextReference } from "./composer/context-types";
import * as drafts from "./composer/drafts.svelte";
import { promptAttachments } from "./composer/images";
import type { SendMode } from "./composer/types";
import { Front } from "./computers/front.svelte";
import type { ContextView } from "./context-meter.svelte";
import { bindAgentGate, onAgentEvent, requestAgent, sendAgent } from "./desktop";
import { DictionaryStore } from "./dictionary.svelte";
import { t } from "./i18n.svelte";
import { IdeWorkspace } from "./ide.svelte";
import { ModuleStore } from "./modules/store.svelte";
import { applyPreferences, preferences } from "./preferences.svelte";
import { rejectInvalidPrompt } from "./prompt-limit";
import { TaskActivity } from "./run/activity.svelte";
import { afterReplay, isSessionEvent } from "./run/attach";
import { backgroundEvent } from "./run/background";
import { Checkpoints } from "./run/checkpoints.svelte";
import { RunControls } from "./run/controls.svelte";
import { loadChat } from "./run/history-requests";
import { listenIntents } from "./run/intents";
import { MessageHistory } from "./run/message-history.svelte";
import { type ModelHost, RunModels } from "./run/model";
import { interruptedToast, threadError } from "./run/notices";
import { Projects } from "./run/projects.svelte";
import { Reconnect } from "./run/reconnect";
import { serviceRecovery } from "./run/service-recovery.svelte";
import * as sessionList from "./run/sessions";
import { StorageMigration } from "./run/storage-migration.svelte";
import { TaskCommands } from "./run/task-commands";
import { type SessionEvent, TaskView } from "./run/view.svelte";
import { errorMessage as message } from "./run-errors";
import { storedReasoning, uniqueId } from "./run-helpers";
import { listenTaskEvents, refreshTasks, type TaskHost } from "./run-tasks";
import { extensions } from "./settings/extensions.svelte";
import { TerminalStore } from "./terminal/store.svelte";
import { toast } from "./toast.svelte";
import { TwinStore } from "./twin.svelte";
import type {
  AgentEvent,
  AgentInfo,
  AgentSessionSummary,
  Project,
  ReasoningChoice,
  TaskStatusKind,
} from "./types";
import { focusComposer, taskStatus } from "./ui-polish";
import { UserProfile } from "./user-profile.svelte";
export class RunStore implements TaskHost, ModelHost {
  readonly profile = new UserProfile();
  readonly dictionary = new DictionaryStore();
  readonly migration = new StorageMigration();
  readonly directories = new Projects();
  readonly twin = new TwinStore();
  readonly modules = new ModuleStore(() => this.#sessionId);
  readonly ide = new IdeWorkspace();
  readonly terminals = new TerminalStore();
  info = $state<AgentInfo | null>(null);
  connection = $state<"connecting" | "ready" | "offline">("connecting");
  commands = $state<CustomCommandInfo[]>([]);
  reasoning = $state<ReasoningChoice>(storedReasoning());
  variant = $state<string | undefined>(undefined);
  difficulty = $state<Difficulty>("standard");
  readonly #models = new RunModels(this);
  get modelChange(): Promise<void> {
    return this.#models.ready(this.#sessionId);
  }
  sessions = $state<AgentSessionSummary[]>([]);
  activeTask = $state("current");
  openingTask = $state<string | null>(null);
  get contextMentions() {
    return contextMentions(this.ide.context, this.sessions, extensions.mcp);
  }
  get sendMode(): SendMode {
    return this.view.isTalker ? "steer" : preferences.followUpBehavior;
  }
  files = $state<string[]>([]);
  readonly activity = new TaskActivity();
  readonly view = new TaskView({ checkpointSaved: () => void this.checkpoints.refresh() });
  readonly history = new MessageHistory({
    view: this.view,
    sessionId: () => this.#sessionId,
    connected: () => this.connection === "ready",
    modelReady: () => this.modelChange,
    reasoning: () => this.reasoning,
    difficulty: () => this.difficulty,
    reload: (id) => this.#open(id),
  });
  readonly controls = new RunControls(
    this.view,
    () => this.#sessionId,
    () => this.connection === "ready",
    () => this.continue(),
  );
  readonly task = new TaskCommands(this.view, () => this.#sessionId);
  readonly checkpoints = new Checkpoints({
    sessionId: () => this.#sessionId,
    ready: () => this.connection === "ready" && !this.openingTask && !this.directories.switching,
    onRestored: () => this.view.thread.clearFiles(),
  });
  #sessionId: string | null = null;
  #buffer: { id: string; events: SessionEvent[] } | null = null;
  #loadSequence = 0;
  #configErrorShown = false;
  #projectSequence = 0;
  #attached = false;
  readonly #reconnect = new Reconnect();
  readonly front = new Front(this.#reconnect);
  get title(): string {
    return this.view.title;
  }
  set title(value: string) {
    this.view.title = value;
  }
  get busy(): boolean {
    return this.view.busy || this.history.changing;
  }
  get project(): string {
    return this.info?.projectRoot === null ? "" : this.info?.project || t("project");
  }
  get branch(): string {
    return this.info?.branch ?? "";
  }
  get model(): string {
    return this.info?.model || t("model");
  }
  get provider(): string {
    return this.info?.provider || "";
  }
  get userName(): string {
    return this.profile.name ?? (this.info?.user || t("you"));
  }
  get contextView(): ContextView {
    return this.view.contextView(this.info?.contextWindow ?? 0);
  }
  get projects(): Project[] {
    return this.directories.groups(this.info, this.sessions, (session) => this.statusOf(session));
  }
  statusOf(session: AgentSessionSummary): TaskStatusKind {
    const state = this.activity.of(session.id);
    return taskStatus(session.stopReason, { ...state, running: this.isRunning(session.id) });
  }
  isRunning(id: string): boolean {
    return this.activity.of(id).running || (id === this.#sessionId && this.view.busy);
  }
  connect(): () => void {
    const unbind = bindAgentGate(serviceRecovery);
    const offAgent = onAgentEvent((event) => this.handle(event));
    const offTasks = listenTaskEvents(this);
    const offIntents = listenIntents({
      approval: (sessionId, id, choice, feedback) =>
        void this.task.respondApproval(sessionId, id, choice, feedback),
      questionAnswer: (sessionId, id, answers, note) =>
        void this.task.respondQuestion(sessionId, id, answers, note),
      questionDismiss: (sessionId, id, note) => void this.task.dismissQuestion(sessionId, id, note),
      cancelTool: (callId) => void this.task.cancelTool(callId),
      continueTask: () => this.controls.continue(),
      compactContext: (focus) => void this.task.compact(focus),
      controlCompaction: (a) => (a === "stop" ? this.stop() : void this.task.controlCompaction(a)),
      stopJob: (id) => void this.task.stopJob(id),
    });
    const offModules = this.modules.watch(() => this.connection === "ready");
    const offDrafts = drafts.listenComposerDrafts();
    if (!sendAgent({ type: "hello" })) this.connection = "offline";
    return () => {
      for (const stop of [offTasks, offIntents, offAgent, offModules, offDrafts, unbind]) stop();
      this.controls.dispose();
      this.#reconnect.dispose();
      serviceRecovery.reset();
      this.twin.dispose();
    };
  }
  handle(event: AgentEvent): void {
    this.ide.handle(event);
    if (isSessionEvent(event)) {
      this.#sessionEvent(event);
      return;
    }
    switch (event.type) {
      case "storage.migration":
        this.migration.handle(event);
        return;
      case "projects.changed":
        if (event.pending) this.directories.waiting(event.pending, this.front.key);
        else if (this.connection === "ready" && !this.migration.snapshot)
          void (this.directories.switching ? this.directories.refresh() : this.refreshSessions());
        return;
      case "session.open":
        if (event.id === this.openingTask) return;
        void this.selectTask(event.id).catch((error: unknown) =>
          toast.error(t("Could not open task: {0}", [message(error)])),
        );
        return;
      case "status":
        this.#status(event);
        return;
      case "terminal.event":
        this.terminals.handle(event.event);
        return;
      case "response":
        if (!event.ok && event.requestId)
          this.view.failed(event.error ?? t("Could not send"), "run_rejected", event.requestId);
        return;
      case "error":
        if (event.code === "project_locked") this.#reconnect.hold();
        if (!event.sessionId || event.sessionId === this.#sessionId) this.view.error(event);
        else toast.error(`«${this.#titleOf(event.sessionId)}»: ${event.message}`);
        return;
      case "agent.exit":
        this.#exit(event.message, event.restarting);
        return;
      case "project.changed":
        this.#projectChanged(event.cwd, event.location);
        return;
      case "sessions.interrupted":
        this.#interrupted(event.interrupted, event.resumed);
        return;
    }
  }
  submit(
    text: string,
    mode: SendMode = this.sendMode,
    attachments: string[] = [],
    contexts: ContextReference[] = [],
    inlineImages: InlineImage[] = [],
    origin?: import("../../../shared/lines").LinesMessageOrigin,
    voiceShare?: number,
  ): boolean {
    if (text.trim().length === 0 && attachments.length === 0) return false;
    const sessionId = this.#sessionId;
    if (serviceRecovery.blocked || this.front.away || this.history.changing) return false;
    if (this.view.questions.takeFeedback(text, attachments.length)) return true;
    if (!this.view.busy || !sessionId)
      return this.start(text, attachments, contexts, false, inlineImages, origin, voiceShare);
    if (rejectInvalidPrompt(text, inlineImages)) return false;
    const generation = this.view.generation;
    const type = mode === "steer" ? "steer" : "queue.add";
    const extra = promptAttachments(attachments, contexts, inlineImages);
    if (origin && type === "steer") Object.assign(extra, { origin });
    if (voiceShare) Object.assign(extra, { voiceShare });
    requestAgent({ type, sessionId, id: uniqueId("q"), text, ...extra }, 10_000)
      .then((response) => {
        if (this.#sessionId === sessionId && this.view.generation === generation)
          this.view.attach(response.state);
      })
      .catch((error: unknown) => toast.error(t("Message was not queued: {0}", [message(error)])));
    return true;
  }
  continue = (): boolean => this.start("/continue", [], [], true);
  start(
    text: string,
    attachments: string[] = [],
    contexts: ContextReference[] = [],
    continuation = false,
    inlineImages: InlineImage[] = [],
    origin?: import("../../../shared/lines").LinesMessageOrigin,
    voiceShare?: number,
  ): boolean {
    if (serviceRecovery.blocked || this.front.away || this.busy || this.migration.snapshot)
      return false;
    if (rejectInvalidPrompt(text, inlineImages)) return false;
    const sessionId = this.ensureSession();
    const clientId = continuation
      ? this.view.beginContinuation()
      : this.view.begin(text, inlineImages);
    const prompt = continuation ? "" : text;
    const list = this.sessions;
    this.sessions = sessionList.startedInlineSessions(list, sessionId, prompt, inlineImages);
    const project = this.#projectSequence;
    const dispatch = (): boolean => {
      if (project !== this.#projectSequence) return false;
      const sent = sendAgent({
        type: "run",
        prompt: text,
        ...(origin ? { origin } : {}),
        ...(voiceShare ? { voiceShare } : {}),
        sessionId,
        clientId,
        requestId: clientId,
        ...(continuation ? { continuation: true } : {}),
        ...this.#models.runOptions(sessionId),
        ...promptAttachments(attachments, contexts, inlineImages),
      });
      if (!sent)
        this.view.failed(
          t("The core is only available in the app. Open the Electron window."),
          "bridge",
          clientId,
        );
      return sent;
    };
    if (this.#models.pending(sessionId)) void this.modelChange.then(dispatch);
    else if (!dispatch()) return false;
    focusComposer();
    return true;
  }
  sessionId = (): string | null => this.#sessionId;
  ensureSession(id = uniqueId("s")): string {
    const sessionId = this.#sessionId ?? id;
    if (this.#sessionId === null) {
      drafts.moveComposerDraft(drafts.composerDrafts.task, drafts.composerTaskKey(sessionId));
      this.#sessionId = sessionId;
      this.activeTask = sessionId;
      drafts.setComposerTask(sessionId);
      this.#models.focus(sessionId);
    }
    return sessionId;
  }
  stop = (): void => this.controls.stop();
  repeat(prompt?: string): void {
    const next = prompt ?? this.view.lastPrompt;
    if (next && !this.view.busy) this.start(next);
    else if (this.#reconnect.held) sendAgent({ type: "hello" });
  }
  newTask(): void {
    this.#cancelOpen();
    this.#show(null);
  }
  #cancelOpen(): void {
    this.#loadSequence += 1;
    this.#buffer = null;
    this.openingTask = null;
  }
  selectTask = async (id: string) => (id === this.activeTask ? this.#cancelOpen() : this.#open(id));
  async refreshSessions(): Promise<void> {
    if (this.connection !== "ready" || this.migration.snapshot) return;
    const project = this.#projectSequence;
    const current = () => project === this.#projectSequence;
    await Promise.all([refreshTasks(this, current), this.directories.refresh()]);
    if (current()) this.directories.switching = false;
  }
  async loadCommands(): Promise<void> {
    if (this.connection !== "ready" || this.migration.snapshot) return;
    try {
      const response = await requestAgent({ type: "commands.list" }, 15_000);
      this.commands = response.commands ?? [];
    } catch {
      this.commands = [];
    }
  }
  async loadFiles(): Promise<void> {
    if (this.files.length > 0) return;
    try {
      const response = await requestAgent({ type: "files.list" }, 15_000);
      this.files = response.files ?? [];
    } catch {}
  }
  setSendMode = (mode: SendMode): void => {
    preferences.followUpBehavior = mode;
  };
  setReasoning = (value: ReasoningChoice): void => {
    void this.#models.reasoning(value);
  };
  setDifficulty = (value: Difficulty): void => this.#models.difficulty(value);
  setModel = (provider: string, model: string): Promise<void> =>
    this.#models.choose(provider, model);
  setVariant = (value: string | undefined): Promise<void> => this.#models.variant(value);
  #titleOf = (id: string): string =>
    this.sessions.find((session) => session.id === id)?.title || t("task");
  #show(id: string | null): void {
    this.history.set([]);
    this.modules.reset();
    this.view.reset(id ? this.#titleOf(id) : "");
    this.#sessionId = id;
    this.checkpoints.reset();
    if (id) void this.checkpoints.refresh();
    this.activeTask = id ?? "current";
    drafts.setComposerTask(this.activeTask);
    this.#models.focus(id);
  }
  async #open(id: string): Promise<void> {
    const ticket = ++this.#loadSequence;
    const modelRevision = this.#models.revision(id);
    this.#buffer = { id, events: [] };
    this.openingTask = id;
    try {
      const current = () => ticket === this.#loadSequence;
      const chat = await loadChat(id, current);
      if (!current()) return;
      const buffered = this.#buffer?.events ?? [];
      this.#buffer = null;
      this.#models.restore(id, [...chat.events, ...buffered], undefined, modelRevision);
      const shownRevision = this.#models.revision(id);
      this.#show(id);
      this.history.set(chat.messageVersions);
      this.view.restore(chat.events);
      for (const event of afterReplay(buffered, chat.replay)) this.view.apply(event);
      this.openingTask = null;
      focusComposer();
      // The history is enough to read the chat; the core wakes the session behind it.
      const status = await requestAgent({ type: "status", sessionId: id });
      if (this.#sessionId !== id) return;
      this.#models.restore(id, [], status.info, shownRevision);
      this.view.attach(status.state);
    } catch (error) {
      if (ticket === this.#loadSequence) {
        this.#buffer = null;
        toast.error(t("Could not open the task. Select it again. {0}", [message(error)]));
      }
    } finally {
      if (ticket === this.#loadSequence) this.openingTask = null;
    }
  }
  #sessionEvent(event: SessionEvent): void {
    this.activity.apply(event);
    if (event.type === "model.selected") this.#models.selected(event);
    const isStart = event.type === "session.started" && !event.internal;
    const userStart = isStart && !event.resumed && !event.continuation;
    this.sessions = sessionList.sessionsAfter(this.sessions, event);
    if (
      event.sessionId === this.#sessionId &&
      !this.#buffer &&
      (userStart || event.type === "steer.applied" || event.type === "session.finished")
    )
      void this.history.refresh();
    if (this.#buffer?.id === event.sessionId) this.#buffer.events.push(event);
    else if (event.sessionId === this.#sessionId) this.view.apply(event);
    else backgroundEvent(event, this.sessions, () => void this.checkpoints.refresh());
  }
  #status(event: Extract<AgentEvent, { type: "status" }>): void {
    const restored = serviceRecovery.connected();
    this.front.at(event.cwd, event.location);
    applyPreferences(event.ui);
    const { type: _type, ...info } = event;
    this.#models.status(info);
    this.connection = "ready";
    if (this.migration.runtimeReady()) {
      void this.refreshSessions();
      void this.checkpoints.refresh();
      void this.loadCommands();
    }
    if (!this.twin.snapshot && !this.twin.busy) void this.twin.load();
    this.activity.sync(event.sessions ?? []);
    if (event.sessionId === this.#sessionId) this.view.attach(event);
    if (event.configError && !this.#configErrorShown) {
      this.#configErrorShown = true;
      this.view.thread.push(threadError(event.configError, "config"));
    }
    if (this.#reconnect.ready() || restored) {
      if (this.#sessionId) void this.#open(this.#sessionId);
      return;
    }
    const first = !this.#attached;
    this.#attached = true;
    if (!first || this.#sessionId !== null || this.view.thread.items.length > 0) return;
    const running =
      event.running && event.sessionId
        ? event.sessionId
        : (event.sessions ?? []).find((entry) => entry.running)?.sessionId;
    const restore = running ?? drafts.savedComposerTask();
    if (restore) void this.#open(restore);
  }
  #exit(reason: string | undefined, planned = false): void {
    this.connection = "offline";
    this.#attached = true;
    if (this.front.elsewhere && (this.front.rejoin(false) || this.front.away)) return;
    this.migration.interrupted();
    this.view.coreLost();
    this.activity.sync([]);
    if (this.#reconnect.held) {
      serviceRecovery.reset();
      return;
    }
    serviceRecovery.lost(planned);
    const scheduled = this.#reconnect.schedule(() => {
      if (!sendAgent({ type: "hello" })) serviceRecovery.failed();
    }, planned);
    if (scheduled) return;
    serviceRecovery.failed();
    if (reason && !this.migration.snapshot)
      this.view.thread.push(threadError(reason, "agent_exit"));
  }
  #projectChanged(cwd: string, location?: string | null): void {
    this.front.at(cwd, location);
    this.#projectSequence++;
    this.#models.reset();
    this.dictionary.reset();
    this.twin.reset();
    this.ide.reset();
    this.terminals.reset();
    this.#attached = false;
    this.directories.leave(this.info, this.sessions, (id) => this.isRunning(id));
    this.sessions = [];
    this.files = [];
    this.activity.clear();
    this.newTask();
    this.info = null;
    this.connection = "connecting";
    this.migration.waitForRuntime();
  }
  #interrupted(interrupted: string[], resumed: string[]): void {
    this.activity.markInterrupted(interrupted, resumed);
    void this.refreshSessions();
    interruptedToast(interrupted.length, resumed.length);
    if (this.#sessionId && interrupted.includes(this.#sessionId)) void this.#open(this.#sessionId);
  }
}
