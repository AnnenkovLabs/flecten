<script lang="ts">
  import { ChatResultSchema } from "../../../shared/chats";
  import { chatLinks } from "../lib/chats";
  import { mcpCall } from "../lib/mcp/app-names";
  import ServerLogo from "./mcp/ServerLogo.svelte";
  import { formatModelName } from "../lib/model-name";
  import { phone } from "../lib/phone.svelte";
  import { selectProjectAt } from "../lib/server/open";
  import ToolSheet from "./remote/ToolSheet.svelte";
  import { asksPerson, browserRequests, requestOpen } from "../lib/browser/requests";
  import { t } from "../lib/i18n.svelte";
  import { expandable } from "../lib/motion";
  import { useChat } from "../lib/run/chat-scope";
  import { cancelToolCall, openSubagent } from "../lib/run/intents";
  import { subagentRole } from "../lib/subagent-presentation";
  import { textArg, toolArgs, toolState } from "../lib/tool-presentation";
  import type { RunSearchFocus } from "../lib/thread-search";
  import type { RunAction } from "../lib/types";
  import Icon from "./Icon.svelte";
  import ModelGlyph from "./ModelGlyph.svelte";
  import SubagentAvatar from "./SubagentAvatar.svelte";
  import ToolDetail from "./ToolDetail.svelte";

  const CODE_SUBJECT_TOOLS = new Set([
    "read",
    "media_read",
    "write",
    "edit",
    "delete",
    "move",
    "grep",
    "glob",
    "bash",
    "terminal",
    "git",
    "lsp",
  ]);

  let { action, repeat = false, searchFocus }: {
    action: RunAction;
    /** The call before it did the same thing, so the word is not shown again. */
    repeat?: boolean;
    searchFocus?: RunSearchFocus | undefined;
  } = $props();
  let expanded = $state(false);
  let wasFailed = false;

  const uid = $props.id();
  const detailId = `tool-detail-${uid}`;
  const side = useChat();
  const status = $derived(toolState(action));
  const call = $derived(mcpCall(action.tool ?? "", action.detail?.resultData));
  const chats = chatLinks();
  const chatArgs = $derived(
    action.tool === "chats" || action.tool === "message_another_chat"
      ? toolArgs(action.detail?.input)
      : undefined,
  );
  /** The chat a finished call was about; the row opens it. */
  const chat = $derived(
    chatArgs ? ChatResultSchema.safeParse(action.detail?.resultData).data : undefined,
  );
  const chatTitle = $derived(
    chatArgs
      ? (chat?.title ?? chats?.title(textArg(chatArgs, "id") || textArg(chatArgs, "chatId")))
      : undefined,
  );
  const startModel = $derived(
    chatArgs && textArg(chatArgs, "operation") === "start"
      ? (chat?.model ?? textArg(chatArgs, "model"))
      : "",
  );
  /** Set for a chat on another computer, also while the call still runs. */
  const computerName = $derived(
    chat?.computer?.name ?? (chatArgs ? textArg(chatArgs, "computer") : ""),
  );
  const requests = browserRequests();
  /** The card below says what is asked, so the row of that call only says who waits. */
  const held = $derived(
    action.running === true &&
      action.tool === "browser_act" &&
      asksPerson(action.detail?.input) &&
      requestOpen(requests, side?.id),
  );
  const label = $derived(held ? t("Waiting for you") : action.label);
  const summarySubject = $derived(
    held ? "" : (action.explanation ?? chatTitle ?? action.subject),
  );
  const isCodeSubject = $derived(
    !action.explanation && action.tool !== undefined && CODE_SUBJECT_TOOLS.has(action.tool),
  );

  $effect(() => {
    const failed = action.failed === true && Boolean(action.detail?.error);
    if (!phone.current && failed && !wasFailed) expanded = true;
    wasFailed = failed;
  });
  $effect(() => {
    if (searchFocus && (searchFocus.openDetail || searchFocus.openTechnical)) expanded = true;
  });

  function openChat(): void {
    if (!chat) return;
    // A chat elsewhere is opened in its folder on that computer.
    if (chat.computer && chat.cwd)
      void selectProjectAt(
        { path: chat.cwd, projectRoot: chat.cwd, location: chat.computer.id },
        chat.sessionId,
      );
    else chats?.open(chat.sessionId);
  }

  function toggle(): void {
    if (action.subagent) {
      openSubagent(action.subagent.id);
      return;
    }
    expanded = !expanded;
  }

  function onKeydown(event: KeyboardEvent): void {
    if (event.key !== "Enter" && event.key !== " ") return;
    event.preventDefault();
    if (event.repeat) return;
    toggle();
  }
</script>

<div class="action-item" class:is-failed={action.failed} class:is-running={action.running} class:is-repeat={repeat} data-action-id={action.id}>
  <div class="action-line">
    <button
      class="action"
      type="button"
      aria-expanded={action.subagent ? undefined : expanded}
      aria-controls={action.subagent ? `pane-subagent:${action.subagent.id}` : detailId}
      data-tooltip={action.subagent
        ? `${action.subagent.name} · ${subagentRole(action.subagent.agent)}`
        : `${label}${summarySubject ? ` · ${summarySubject}` : ""}. ${expanded ? t("Hide details") : t("Show details")}`}
      onclick={toggle}
      onkeydown={onKeydown}
    >
      <span class="action-icon" aria-hidden="true">
        {#if action.subagent}
          <SubagentAvatar variant={action.subagent.avatar} size={18} />
        {:else if call}
          <ServerLogo id={call.server} address={call.address} src={call.icon} />
        {:else}
          <Icon name={action.icon} size={14} />
        {/if}
      </span>
      <span class="action-content" class:is-subagent={action.tool === "task"}>
        <span class="action-label">{action.subagent?.name ?? label}</span>
        {#if action.subagent}
          <span class="action-subject">{subagentRole(action.subagent.agent)}</span>
        {:else if summarySubject && action.tool !== "task"}
          <span class="action-subject" class:is-code={isCodeSubject} class:is-fitted={startModel}>{summarySubject}</span>
        {/if}
        {#if startModel}
          <span class="action-model">
            <ModelGlyph modelId={startModel} size={14} />{formatModelName(startModel)}
          </span>
        {/if}
        {#if computerName}
          <span class="action-meta">{computerName}</span>
        {/if}
      </span>
      <span class="action-trail">
        {#if status && !(phone.current && action.running)}
          <span class="action-state" class:is-running={action.running} class:is-failed={action.failed}>
            {t(status)}
          </span>
        {/if}
        {#if action.meta}
          <span class="action-meta">{action.meta}</span>
        {/if}
        {#if action.add || action.del}
          <span class="action-diff">
            {#if action.add}<span class="action-meta add">+{action.add}</span>{/if}
            {#if action.del}<span class="action-meta del">−{action.del}</span>{/if}
          </span>
        {/if}
        {#if action.duration}<span class="action-time">{action.duration}</span>{/if}
        <span class="chevron" class:is-open={expanded}>
          <Icon name="chevron-right" size={12} />
        </span>
      </span>
    </button>
    {#if chat && chats}
      <button class="action-open" type="button" onclick={openChat}>
        {t("Open chat")}
      </button>
    {/if}
    {#if !phone.current}<button
      class="action-cancel"
      class:is-inactive={!action.running || Boolean(action.subagent)}
      type="button"
      disabled={!action.running}
      aria-hidden={!action.running ? true : undefined}
      data-tooltip={t("Cancel call: the process will stop and the model will be notified of the cancellation")}
      aria-label={t("Cancel: {0}", [action.label])}
      onclick={() => cancelToolCall(side?.id, action.id)}
    >
      <Icon name="stop" size={12} /><span>{t("Stop tool")}</span>
    </button>{/if}
  </div>

  {#if phone.current}
    {#if expanded}<ToolSheet {action} id={detailId} close={() => expanded = false} />{/if}
  {:else}
  <div class="action-detail" id={detailId} use:expandable={expanded}>
    <ToolDetail {action} openTechnical={searchFocus?.openTechnical === true} />
  </div>
  {/if}
</div>

<style>
  .action-item {
    min-width: 0;
  }

  .action-line {
    display: flex;
    align-items: center;
    gap: 4px;
    min-width: 0;
  }

  .action-cancel {
    display: inline-flex;
    flex: none;
    align-items: center;
    gap: 4px;
    height: 28px;
    padding: 0 8px;
    border-radius: calc(6px * var(--round));
    color: var(--muted);
    font-size: 12px;
    transition:
      background 160ms var(--ease),
      color 160ms var(--ease);
  }

  .action-cancel:hover {
    background: rgba(226, 162, 162, 0.1);
    color: var(--error);
  }

  .action-cancel.is-inactive {
    display: none;
  }

  .action {
    display: flex;
    align-items: center;
    gap: 8px;
    flex: 1;
    min-width: 0;
    min-height: 28px;
    padding: 2px 6px;
    border-radius: calc(6px * var(--round));
    color: var(--text-2);
    font-size: 13px;
    line-height: 1.4;
    text-align: left;
    transition:
      background 150ms var(--ease),
      color 150ms var(--ease);
  }

  .action:hover {
    background: color-mix(in srgb, var(--text) 4%, transparent);
  }

  .action:focus-visible {
    outline: 2px solid var(--primary);
    outline-offset: 1px;
  }

  .action-icon {
    display: grid;
    place-items: center;
    width: 16px;
    height: 16px;
    flex: none;
    color: var(--muted);
  }

  .action-item.is-failed .action-icon,
  .action-item.is-failed .action-label {
    color: var(--warning);
  }

  .action-content {
    display: flex;
    align-items: baseline;
    gap: 6px;
    flex: 1;
    min-width: 0;
    overflow: hidden;
  }

  .action-label {
    flex: none;
    max-width: 52%;
    overflow: hidden;
    color: var(--text-2);
    font-weight: 450;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .action-subject {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    color: var(--muted);
    font-size: 12.5px;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .action-subject.is-code {
    font-size: 12px;
  }

  .action-subject.is-fitted {
    flex: 0 1 auto;
  }

  .action-model {
    display: inline-flex;
    flex: none;
    align-items: center;
    align-self: center;
    gap: 4px;
    color: var(--muted);
    font-size: 12px;
    white-space: nowrap;
  }

  .action-open {
    flex: none;
    height: 28px;
    padding: 0 8px;
    border-radius: calc(6px * var(--round));
    color: var(--text-2);
    font-size: 12px;
    transition:
      background 150ms var(--ease),
      color 150ms var(--ease);
  }

  .action-open:hover {
    background: color-mix(in srgb, var(--text) 4%, transparent);
    color: var(--text);
  }

  .action-open:focus-visible {
    outline: 2px solid var(--primary);
    outline-offset: 1px;
  }

  .action-trail {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    flex: none;
    margin-left: auto;
  }

  .action-state {
    color: var(--muted);
    font-size: 12px;
    white-space: nowrap;
  }

  .action-state.is-running {
    color: var(--text-2);
  }

  .action-state.is-failed {
    color: var(--warning);
  }

  .action-diff {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    font-variant-numeric: tabular-nums;
  }

  .action-meta {
    max-width: 180px;
    overflow: hidden;
    color: var(--muted);
    font-size: 12px;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-variant-numeric: tabular-nums;
  }

  .action-meta.add {
    color: var(--add);
  }

  .action-meta.del {
    color: var(--del);
  }

  .action-time {
    min-width: 36px;
    color: var(--muted);
    font-size: 12px;
    text-align: right;
    white-space: nowrap;
    font-variant-numeric: tabular-nums;
  }

  .chevron {
    display: grid;
    place-items: center;
    width: 14px;
    height: 14px;
    flex: none;
    color: var(--muted);
    opacity: 0.6;
    transition:
      transform 180ms var(--ease),
      opacity 150ms var(--ease);
  }

  .action:hover .chevron {
    opacity: 1;
  }

  .chevron.is-open {
    transform: rotate(90deg);
  }

  .action-detail {
    min-width: 0;
  }
</style>
