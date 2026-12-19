<script lang="ts">
  import type { Difficulty } from "../../../shared/difficulty";
  import type { SummaryInteraction } from "../../../shared/summary-interaction";
  import { t } from "../lib/i18n.svelte";
  import type { PickedFile } from "../lib/composer/attachments";
  import { userPrompts } from "../lib/composer/prompt-history";
  import type { MentionItem, QueuedMessage, SendMode, SkillCommand } from "../lib/composer/types";
  import type { ComponentProps } from "svelte";
  import type { ComposerEdit } from "../lib/message-types";
  import type { ContextView } from "../lib/context-meter.svelte";
  import type { NewSessionProject, NewSessionTask } from "../lib/new-session";
  import type { SummaryDestination } from "../lib/markdown/summary-navigation";
  import type { PendingQuestionItem } from "../lib/run/questions.svelte";
  import { latestTodosFromThread } from "../lib/run/todos";
  import type { TwinView } from "../lib/run/twin-view.svelte";
  import type {
    AgentBudget,
    AgentJob,
    PendingToolCall,
    ProviderInfo,
    ReasoningChoice,
    ThreadItem,
  } from "../lib/types";
  import Composer from "./Composer.svelte";
  import ApprovalDock from "./ApprovalDock.svelte";
  import NewSession from "./new-session/NewSession.svelte";
  import QuestionDock from "./QuestionDock.svelte";
  import RunStrip from "./RunStrip.svelte";
  import TodoDock from "./TodoDock.svelte";
  import Toast from "./Toast.svelte";
  import Thread from "./Thread.svelte";

  interface ComposerConfig {
    context: ContextView;
    commands: readonly SkillCommand[];
    providers: ProviderInfo[];
    provider: string;
    model: string;
    reasoning: ReasoningChoice;
    difficulty: Difficulty;
    variant?: string | undefined;
  }

  interface Props {
    taskId: string;
    project: string;
    cwd: string;
    stopping: boolean;
    canContinue: boolean;
    controlCooldown: boolean;
    onContinue: () => void;
    items: ThreadItem[];
    live: boolean;
    liveLabel: string;
    retryUntil?: number | undefined;
    pendingCalls: PendingToolCall[];
    busy: boolean;
    isTalker: boolean;
    historyDisabled?: boolean;
    focusToken: number;
    composer: ComposerConfig;
    onOpenChanges: (path?: string) => void;
    onNavigateSummary: (destination: SummaryDestination) => void;
    onSummaryInteraction: (taskId: string, summaryId: string, interaction: SummaryInteraction) => void;
    onRepeat: (prompt?: string) => void;
    onEditMessage?: (messageId: string, text: string) => void;
    editing?: ComposerEdit | null;
    onCancelEdit?: () => void;
    onSaveEdit?: ComponentProps<typeof Composer>["onSaveEdit"];
    onSelectVersion?: (messageId: string, variantId: string) => Promise<boolean>;
    onModelSelect: (provider: string, model: string) => void;
    onReasoningChange: (value: ReasoningChoice) => void;
    onDifficultyChange: (value: Difficulty) => void;
    onVariantChange: (value: string | undefined) => void;
    queued: QueuedMessage[];
    sendMode: SendMode;
    files: string[];
    contexts: MentionItem[];
    tasks: NewSessionTask[];
    recentProjects: NewSessionProject[];
    onRequestFiles: () => void;
    onCommand: (name: string, args: string) => void;
    onPickAttachments: () => Promise<PickedFile[]>;
    onPasteImage: () => Promise<PickedFile | null>;
    onCompact: (focus?: string) => void;
    onSend: ComponentProps<typeof Composer>["onSend"];
    onSelectTask: (id: string) => void;
    onSelectProject: (id: string) => void;
    onChooseFolder: () => void;
    onChooseProjectless: () => void;
    onQueueSend: (id: string) => void;
    onQueueEdit: (id: string, text: string) => void;
    onQueueRemove: (id: string) => void;
    onSendModeChange: (mode: SendMode) => void;
    onStop: () => void;
    progress: import("../lib/run/progress.svelte").ProgressView;
    jobs: AgentJob[];
    budget: AgentBudget | null;
    questions?: PendingQuestionItem[];
    twin?: TwinView | undefined;
    twinEnabled?: boolean | undefined;
    onOpenTwin?: (() => void) | undefined;
    onOpenModels?: (() => void) | undefined;
  }

  let {
    taskId,
    project,
    cwd,
    stopping,
    canContinue,
    controlCooldown,
    onContinue,
    items,
    live,
    liveLabel,
    retryUntil,
    pendingCalls,
    busy,
    isTalker,
    historyDisabled,
    focusToken,
    composer,
    onOpenChanges,
    onNavigateSummary,
    onSummaryInteraction,
    onRepeat,
    onEditMessage,
    editing,
    onCancelEdit,
    onSaveEdit,
    onSelectVersion,
    onModelSelect,
    onReasoningChange,
    onDifficultyChange,
    onVariantChange,
    queued,
    sendMode,
    files,
    contexts,
    tasks,
    recentProjects,
    onRequestFiles,
    onCommand,
    onPickAttachments,
    onPasteImage,
    onCompact,
    onSend,
    onSelectTask,
    onSelectProject,
    onChooseFolder,
    onChooseProjectless,
    onQueueSend,
    onQueueEdit,
    onQueueRemove,
    onSendModeChange,
    onStop,
    progress,
    jobs,
    budget,
    questions = [],
    twin,
    twinEnabled = false,
    onOpenTwin,
    onOpenModels,
  }: Props = $props();

  const todos = $derived(latestTodosFromThread(items));
  const hasBlockingDock = $derived(
    questions.length > 0 || items.some((item) => item.kind === "approval" && item.state === "pending"),
  );
</script>

{#snippet heroComposer()}
  {@render composerView("hero")}
{/snippet}

{#snippet composerView(layout: "dock" | "hero")}
  <Composer
    running={busy}
    {isTalker}
    {stopping}
    {canContinue}
    {controlCooldown}
    {onContinue}
    {focusToken}
    {layout}
    placeholder={layout === "hero" ? t("Describe the task…") : t("Message the agent…")}
    context={composer.context}
    commands={composer.commands}
    providers={composer.providers}
    provider={composer.provider}
    model={composer.model}
    reasoning={composer.reasoning}
    difficulty={composer.difficulty}
    variant={composer.variant}
    {sendMode}
    {queued}
    {files}
    {contexts}
    historyPrompts={userPrompts(items)}
    {onRequestFiles}
    {onCommand}
    {onCompact}
    {onPickAttachments}
    {onPasteImage}
    {onModelSelect}
    {onReasoningChange}
    {onDifficultyChange}
    {onVariantChange}
    {onSend}
    {editing}
    editBlocked={historyDisabled}
    {onCancelEdit}
    {onSaveEdit}
    {onQueueSend}
    {onQueueEdit}
    {onQueueRemove}
    {onSendModeChange}
    {onStop}
    {twin}
    {twinEnabled}
    {onOpenTwin}
    {onOpenModels}
  />
{/snippet}

<section class="main" id="pane-thread" role={items.length > 0 || live ? "tabpanel" : undefined}
  aria-labelledby={items.length > 0 || live ? "tab-thread" : undefined}>
  {#if items.length === 0 && !live}
    <NewSession
      project={project ? { id: cwd || "current", name: project, path: cwd } : null}
      {recentProjects}
      {tasks}
      {busy}
      composer={heroComposer}
      {onSelectProject}
      {onChooseFolder}
      {onChooseProjectless}
      {onSelectTask}
    />
    <!-- The start screen keeps its greeting and project in view: notices rise from the bottom. -->
    <div class="dock is-edge"><Toast /></div>
  {:else}
    <Thread
      {taskId}
      {items}
      {live}
      {liveLabel}
      {retryUntil}
      {pendingCalls}
      {busy}
      {historyDisabled}
      {onOpenChanges}
      {onNavigateSummary}
      {onSummaryInteraction}
      {onRepeat}
      {onEditMessage}
      {onSelectVersion}
    />
    <div class="dock">
      <Toast />
      <TodoDock items={hasBlockingDock ? [] : todos} {busy} {progress} />
      <RunStrip {jobs} {budget}
        persistentSince={busy && composer.difficulty === "persistent" ? progress.current?.startedAt : undefined} />
      <QuestionDock items={questions} />
      <ApprovalDock {items} />
      {@render composerView("dock")}
    </div>
  {/if}
</section>

<style>
  /* Composer with the run strip: notices rise above it instead of covering it. */
  .dock {
    position: relative;
    flex: none;
  }

  .dock.is-edge {
    bottom: 18px;
    height: 0;
  }

  .main {
    display: flex;
    flex-direction: column;
    flex: 1;
    min-width: 0;
    min-height: 0;
    background:
      linear-gradient(180deg, rgba(240, 239, 237, 0.035), transparent 220px),
      var(--bg);
  }
</style>
