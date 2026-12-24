<script lang="ts">
  import { onDestroy, onMount, setContext, untrack } from "svelte";
  import { type CommandSource, commandsKey } from "../../lib/composer/command-tag";
  import { userPrompts } from "../../lib/composer/prompt-history.svelte";
  import { computers } from "../../lib/computers/store.svelte";
  import { pasteImage, pickAttachments } from "../../lib/desktop";
  import type { Dock } from "../../lib/dock/dock.svelte";
  import { exportThreadMarkdown } from "../../lib/export-thread";
  import { fileViewer } from "../../lib/file-viewer.svelte";
  import { t } from "../../lib/i18n.svelte";
  import type { SummaryDestination } from "../../lib/markdown/summary-navigation";
  import { planReview } from "../../lib/plan-review.svelte";
  import { provideChat } from "../../lib/run/chat-scope";
  import { latestTodosFromThread } from "../../lib/run/todos";
  import { conversationLiveState } from "../../lib/run/worker-mirrors";
  import { settings } from "../../lib/settings.svelte";
  import { toast } from "../../lib/toast.svelte";
  import { trackSlashCommand } from "../../lib/telemetry";
  import { MODEL_PICKER_EVENT, type ModelPickerDetail, requestThreadSearch } from "../../lib/ui-polish";
  import ApprovalDock from "../ApprovalDock.svelte";
  import Composer from "../Composer.svelte";
  import ComputerAway from "../computers/ComputerAway.svelte";
  import QuestionDock from "../QuestionDock.svelte";
  import RestoreDialog from "../RestoreDialog.svelte";
  import RunStrip from "../RunStrip.svelte";
  import Thread from "../Thread.svelte";
  import TodoDock from "../TodoDock.svelte";

  let { sessionId, dock, visible }: { sessionId: string; dock: Dock; visible: boolean } = $props();

  // One pane per chat: its tab is keyed by the session, so these never change.
  const run = untrack(() => dock.run);
  const id = untrack(() => sessionId);
  const chat = run.side.open(id);
  provideChat(chat);
  setContext<CommandSource>(commandsKey, () => run.commands);
  onDestroy(() => {
    chat.visible = false;
    run.side.close(id);
  });
  // A chat without a message yet was just started to be written in.
  onMount(() => {
    if (visible && !run.sessions.some((session) => session.id === id)) focusToken = 1;
  });
  let focusToken = $state(0);

  $effect.pre(() => {
    chat.visible = visible;
  });
  $effect(() => {
    void [run.activeTask, run.connection, run.sessions, chat.loaded, chat.failed];
    untrack(() => chat.sync());
  });

  const items = $derived(chat.history.items);
  const live = $derived(conversationLiveState(chat.view));
  const todos = $derived(latestTodosFromThread(items));
  const questions = $derived(chat.view.questions.items);
  const blocked = $derived(
    questions.length > 0 || items.some((item) => item.kind === "approval" && item.state === "pending"),
  );
  const computer = $derived(computers.find(run.front.location));
  const away = $derived(computer?.status === "online" ? undefined : computer);
  const providers = $derived(chat.info?.providers ?? []);
  const provider = $derived(chat.info?.provider || "");
  const model = $derived(chat.info?.model || t("model"));

  function openModels(query: string): void {
    window.dispatchEvent(
      new CustomEvent<ModelPickerDetail>(MODEL_PICKER_EVENT, { detail: { query, chat: id } }),
    );
  }

  /** Changes, history and the pull request beside the conversation are those of the main chat. */
  const elsewhereView = () => toast.show(t("That view belongs to the main chat."));

  function navigate(destination: SummaryDestination): void {
    switch (destination.kind) {
      case "settings": void settings.openPanel(destination.section); break;
      // Opens as a tab of the panel, like every file link of the cards.
      case "file": void fileViewer.open(destination.path, destination.line); break;
      case "models": openModels(""); break;
      case "panel":
        if (destination.panel === "terminal" || destination.panel === "git") dock.open(destination.panel);
        else if (destination.panel !== "thread") elsewhereView();
    }
  }

  function onCommand(name: string, args: string): void {
    trackSlashCommand(name === "rewind" ? "checkpoints" : name === "find" ? "search" : name);
    switch (name) {
      case "undo": case "redo": void chat.checkpoints[name](() => visible); break;
      case "rewind": elsewhereView(); break;
      case "terminal": void dock.newTerminal(); break;
      case "new": dock.newChat(); break;
      case "permissions": void settings.openPanel("permissions"); break;
      case "export": exportThreadMarkdown(chat.title || run.project, chat.view.thread.items); break;
      case "model": openModels(args); break;
      case "compact": chat.compact(args || undefined); break;
      case "find":
        if (items.length === 0) toast.show(t("Open a chat to search it."));
        else requestThreadSearch(args);
        break;
      case "continue": chat.continue(); break;
    }
  }

  /** Escape stops the run of the chat that holds the focus, as it does on the left. */
  function onKeydown(event: KeyboardEvent): void {
    if (event.key !== "Escape" || event.defaultPrevented || event.isComposing || event.repeat) return;
    if (!chat.busy || chat.view.stopping) return;
    if (document.querySelector("dialog[open], :popover-open:not([role=tooltip])")) return;
    event.preventDefault();
    chat.stop();
  }
</script>

<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<div class="side-chat" role="group" data-side-chat={id}
  aria-label={chat.title || t("New chat")} onkeydown={onKeydown}>
  {#if chat.elsewhere}
    <p class="note">{t("This chat is already open in the conversation")}</p>
  {:else if chat.failed && !chat.loaded}
    <p class="note" role="alert">
      {t("This chat could not be opened.")}
      <button class="st-btn" type="button" onclick={() => chat.retry()}>{t("Retry")}</button>
    </p>
  {:else}
    <div class="body" inert={Boolean(chat.opening.id)} aria-busy={Boolean(chat.opening.id)}>
      {#if items.length > 0 || live.live}
        <Thread
          taskId={id}
          {items}
          live={live.live}
          liveLabel={live.liveLabel}
          retryUntil={live.retryUntil ?? chat.view.retry.until}
          pendingCalls={live.pendingCalls}
          busy={chat.busy}
          historyDisabled={chat.history.blocked}
          onOpenChanges={(path) => path && void fileViewer.open(path)}
          onNavigateSummary={navigate}
          onSummaryInteraction={chat.task.summaryInteraction}
          onRepeat={(prompt) => chat.repeat(prompt)}
          onEditMessage={(messageId, text) => chat.history.begin(messageId, text)}
          onSelectVersion={(messageId, variant) => chat.history.select(messageId, variant)}
        />
      {:else}
        <div class="empty">{#if chat.opening.id}<span role="status">{t("Opening task…")}</span>{/if}</div>
      {/if}
      <div class="dock-stack">
        {#if !planReview.waitingIn(id)}
          <TodoDock items={blocked ? [] : todos} busy={chat.busy} progress={chat.view.progress} />
        {/if}
        <RunStrip
          jobs={chat.view.jobs}
          budget={chat.view.taskBudget ?? chat.view.budget}
          planning={chat.view.state?.planning ? chat.view.state.sessionId : undefined}
          chat={id}
          persistentSince={chat.busy && chat.difficulty === "persistent" ? chat.view.progress.current?.startedAt : undefined}
        />
        <QuestionDock items={questions}
          planStart={{ providers, provider, model, project: Boolean(run.project) }} />
        <ApprovalDock {items} />
        <ComputerAway computer={away} live={live.live} />
        <Composer
          offline={away && t("{0} is offline", [away.name])}
          running={chat.busy}
          isTalker={chat.view.isTalker}
          stopping={chat.view.stopping}
          canContinue={chat.controls.canContinue}
          controlCooldown={chat.controls.coolingDown}
          onContinue={() => chat.controls.continue()}
          {focusToken}
          placeholder={planReview.waitingIn(id) ? t("Say what should change in the plan…") : t("Message the agent…")}
          context={chat.view.contextView(chat.info?.contextWindow ?? 0)}
          commands={run.commands}
          {providers}
          {provider}
          {model}
          reasoning={chat.reasoning}
          difficulty={chat.difficulty}
          variant={chat.variant}
          sendMode={chat.sendMode}
          queued={chat.view.queued}
          files={run.files}
          contexts={run.contextMentions}
          historyPrompts={userPrompts(items)}
          onRequestFiles={() => void run.loadFiles()}
          {onCommand}
          onCompact={(focus) => chat.compact(focus)}
          onPickAttachments={pickAttachments}
          onPasteImage={pasteImage}
          onModelSelect={chat.setModel}
          onReasoningChange={chat.setReasoning}
          onDifficultyChange={chat.setDifficulty}
          onVariantChange={chat.setVariant}
          onSend={(...args) => chat.submit(...args)}
          editing={chat.history.editing}
          editBlocked={chat.history.blocked}
          onCancelEdit={() => chat.history.cancel()}
          onSaveEdit={(...args) => chat.history.save(...args)}
          onQueueSend={(queued) => chat.task.sendQueued(queued)}
          onQueueEdit={(queued, text) => chat.task.editQueued(queued, text)}
          onQueueRemove={(queued) => chat.task.removeQueued(queued)}
          onSendModeChange={(mode) => run.setSendMode(mode)}
          onStop={chat.stop}
          onOpenModels={() => void settings.openPanel("models")}
        />
      </div>
    </div>
  {/if}
</div>

{#if chat.checkpoints.prompt && visible}
  <RestoreDialog
    prompt={chat.checkpoints.prompt}
    onResolve={(choice) => void chat.checkpoints.resolve(choice)}
    onDismiss={() => chat.checkpoints.dismiss()}
  />
{/if}

<style>
  .side-chat, .body {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-width: 0;
    min-height: 0;
  }
  .side-chat { height: 100%; overflow: hidden; background: var(--bg); }
  .empty { display: grid; flex: 1; place-items: center; color: var(--muted); font-size: 13px; }
  .dock-stack { position: relative; flex: none; min-width: 0; }
  .note {
    display: flex;
    flex: 1;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: var(--space-2);
    margin: 0;
    padding: 0 var(--space-4);
    color: var(--muted);
    font-size: 13px;
    text-align: center;
  }
  /* A narrow column: the reading gutters of the main pane would leave no room for text. */
  .side-chat :global(.thread-stage .thread-inner) { padding-inline: 14px; }
  .side-chat :global(.composer-wrap) { padding: 10px 10px 12px; }
  .side-chat :global(.approval-dock) { padding-inline: 10px; }
</style>
