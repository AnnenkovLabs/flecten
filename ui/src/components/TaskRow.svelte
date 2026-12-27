<script module lang="ts">
  import type { Snippet } from "svelte";
  import type { Attachment } from "svelte/attachments";
  import type { IconName } from "../lib/types";

  /** How a theme with its own sidebar shows a row. */
  export interface TaskRowLook {
    /** Opens on press, without waiting for the button to come up. */
    instant?: boolean | undefined;
    /** Takes the place of the status icon. */
    tile?: Snippet;
    /** The line under the title. */
    note?: string;
    tone?: "need" | "error" | undefined;
    attach?: Attachment<HTMLElement>;
    /** One more button of the row, next to its menu. */
    action?: { label: string; icon: IconName; run: () => void };
  }
</script>

<script lang="ts">
  import { useDock } from "../lib/dock/dock.svelte";
  import { useLines } from "../lib/lines/store.svelte";
  import Picture from "./lines/Picture.svelte";
  import { shortLinks } from "../lib/link-tags/tag";
  import type { PlaceMark } from "../lib/computers/status";
  import { t } from "../lib/i18n.svelte";
  import { getContext, tick } from "svelte";
  import { checksState, pullState, TONE_COLOR } from "../lib/git/presentation";
  import { type GitStore, gitKey } from "../lib/git/store.svelte";
  import Icon from "./Icon.svelte";
  import ModelGlyph from "./ModelGlyph.svelte";
  import { formatModelName } from "../lib/model-name";
  import { type TaskCardInfo, taskCard } from "../lib/task-card.svelte";
  import { absoluteTime } from "../lib/ui-polish";
  import type { Task, TaskStatusKind } from "../lib/types";
  import TaskMenu from "./TaskMenu.svelte";
  import TaskStatusIcon from "./TaskStatusIcon.svelte";
  const lines = useLines();
  const dock = useDock();
  const git = getContext<GitStore | undefined>(gitKey);

  interface Props {
    task: Task;
    active: boolean;
    onSelect: (id: string) => void;
    onRename: (id: string, title: string) => void;
    onDelete: (id: string) => void;
    actions?: boolean;
    /** A chat another chat runs: indented, showing the model it was given. */
    led?: boolean;
    trailing?: Snippet;
    /** Set for a chat of another computer that no folder row speaks for. */
    place?: PlaceMark | undefined;
    look?: TaskRowLook | undefined;
  }

  let { task, active, onSelect, onRename, onDelete, actions = true, led = false, trailing, place, look }: Props = $props();
  const owner = $derived(task.lineId && lines?.find(task.lineId));
  const model = $derived(led ? task.startedBy?.model : undefined);
  /** Opens this chat in a tab; unset for another project's chat, which has no actions. */
  const beside = $derived(
    actions && dock?.canOpenBeside(task.id) ? () => void dock.openBeside(`chat:${task.id}`) : undefined,
  );

  function onClick(event: MouseEvent): void {
    if (beside && (event.ctrlKey || event.metaKey)) beside();
    else onSelect(task.id);
  }

  const labels: Record<TaskStatusKind, string> = $derived({
    working: t("running"),
    done: t("done"),
    review: t("checking"),
    stopped: t("stopped"),
    error: t("error"),
    waiting: t("waiting"),
    interrupted: t("interrupted"),
  });

  /** The pull request of this chat; failing or running checks colour and name it. */
  const badge = $derived.by(() => {
    const link = git?.pullOf(task.id);
    if (!link) return null;
    const { pull, watching } = link;
    const state = pullState(pull);
    const checks = pull.state === "open" && (pull.checks === "failing" || pull.checks === "pending");
    const { tone, label } = checks ? checksState(pull) : state;
    const title = `#${pull.number} ${pull.title}, ${label}`;
    return {
      icon: state.icon,
      tone,
      watching,
      tooltip: watching ? `${title}, ${t("watched")}` : title,
      spoken: `#${pull.number}, ${label}${watching ? `, ${t("watched")}` : ""}`,
    };
  });

  let menu = $state<ReturnType<typeof TaskMenu>>();
  let input = $state<HTMLInputElement>();
  let editing = $state(false);
  let menuOpen = $state(false);
  let draft = $state("");

  /** A press already opened the chat, so the click that ends it does nothing. */
  let pressed = false;
  function press(event: PointerEvent): void {
    pressed = look?.instant === true && event.pointerType === "mouse" && event.button === 0 && !event.ctrlKey && !event.metaKey;
    if (pressed) onSelect(task.id);
  }
  function click(event: MouseEvent): void {
    if (!pressed) onClick(event);
    pressed = false;
  }

  function contextMenu(event: MouseEvent): void {
    if (!actions || !menu || !(event.currentTarget instanceof HTMLElement)) return;
    event.preventDefault();
    menu.show(event.currentTarget);
  }

  const statusLabel = $derived(labels[task.status]);
  const where = $derived(task.moved ?? (place?.away || place?.tag ? place.tooltip : undefined));

  function card(): TaskCardInfo {
    return {
      title: task.title,
      meta: [task.age, statusLabel].filter(Boolean).join(" · "),
      time: task.updatedAt ? absoluteTime(task.updatedAt) : "",
      facts: [
        ...(badge ? [{ icon: badge.icon, color: TONE_COLOR[badge.tone], text: badge.tooltip }] : []),
        ...(model ? [{ text: formatModelName(model) }] : []),
        ...(where ? [{ text: where }] : []),
      ],
    };
  }

  function startRename(): void {
    draft = task.title;
    editing = true;
    void tick().then(() => {
      input?.focus();
      input?.select();
    });
  }

  function commitRename(): void {
    if (!editing) return;
    editing = false;
    const title = draft.trim();
    if (title && title !== task.title) onRename(task.id, title);
  }

  function onRenameKeydown(event: KeyboardEvent): void {
    if (event.isComposing) return;
    if (event.key !== "Enter" && event.key !== "Escape") return;
    event.preventDefault();
    if (event.key === "Enter") commitRename();
    else editing = false;
    void tick().then(() => menu?.restoreFocus());
  }
</script>

<div
  class="task"
  class:is-active={active}
  class:is-menu-open={menuOpen}
  class:is-led={led}
  class:is-away={place?.away || task.moved !== undefined}
  data-task-active={active ? "true" : undefined}
  {@attach taskCard.describe(card)}
  {@attach look?.attach}
>
  {@render look?.tile?.()}
  {#if editing}
    <input
      class="task-rename"
      bind:this={input}
      bind:value={draft}
      maxlength={72}
      aria-label={t("New task name")}
      onkeydown={onRenameKeydown}
      onblur={commitRename}
    />
  {/if}
  <button
    class="task-row"
    hidden={editing}
    type="button"
    aria-current={active ? "page" : undefined}
    aria-label={[task.title, task.moved ?? (place?.away ? place.tooltip : place?.tag), statusLabel, badge?.spoken, model && formatModelName(model)].filter(Boolean).join(", ")}
    oncontextmenu={contextMenu}
    onpointerdown={press}
    onclick={click}
    onmousedown={(event) => { if (event.button === 1 && beside) event.preventDefault(); }}
    onauxclick={(event) => { if (event.button === 1) beside?.(); }}
  >
    {#if !look?.tile}
      <span class="task-status {task.status}">
        <TaskStatusIcon status={task.status} />
      </span>
    {/if}
    {#if owner}<Picture line={owner.line} size={16} />{/if}
    <span class="task-title">{shortLinks(task.title)}</span>
    {#if look?.note}<span class="task-note" data-tone={look.tone}>{look.note}</span>{/if}
    {#if task.moved}<span class="task-place">{task.moved}</span>
    {:else if place?.tag}<span class="task-place">{place.tag}</span>{/if}
    {#if badge}
      <span class="task-pull" style:color={TONE_COLOR[badge.tone]}>
        <Icon name={badge.icon} size={14} />
        {#if badge.watching}<span class="watch-dot"></span>{/if}
      </span>
    {/if}
    {#if model}
      <span class="task-model">
        <ModelGlyph modelId={model} size={14} />
      </span>
    {/if}
  </button>
  {#if !editing}{@render trailing?.()}{/if}
  {#if look?.action && !editing}
    <button class="task-action" type="button" aria-label={`${look.action.label}: ${task.title}`} data-tooltip={look.action.label}
      onclick={look.action.run}><Icon name={look.action.icon} size={16} /></button>
  {/if}
  {#if actions}
    <TaskMenu bind:this={menu} bind:open={menuOpen} {editing} {task} onRename={startRename} {onDelete} onBeside={beside} />
  {/if}
</div>

<style>
  .task {
    position: relative;
    z-index: 1;
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto auto;
    align-items: center;
    border-radius: calc(7px * var(--round));
  }

  /* The led chat's status icon lines up with the leading chat's title. */
  .task.is-led .task-row {
    padding-inline-start: 32px;
  }

  .task-model {
    display: flex;
    flex: none;
    opacity: 0.7;
  }

  /* With a mouse the menu button takes the place of the model, so the title keeps the width. */
  @media (hover: hover) and (pointer: fine) {
    .task.is-led .task-row {
      grid-area: 1 / 1 / 2 / -1;
      padding-inline-end: 8px;
    }

    .task.is-led > :global(.task-more) {
      grid-area: 1 / 3;
    }

    .task-model {
      transition: opacity var(--t-touch) var(--ease);
    }

    .task:is(.is-active, .is-menu-open, :hover, :focus-within) .task-model {
      opacity: 0;
    }
  }

  .task.is-away {
    opacity: 0.6;
  }

  .task-place {
    flex: none;
    max-width: 88px;
    overflow: hidden;
    color: var(--muted);
    font-size: 12px;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .task.is-menu-open:not(.is-active) {
    background: var(--raised);
  }

  .task-row {
    display: flex;
    min-width: 0;
    align-items: center;
    gap: 8px;
    width: 100%;
    height: var(--task-row-height, var(--side-row-h, 30px));
    padding: 0 4px 0 6px;
    border-radius: calc(6px * var(--round));
    background: transparent;
    color: var(--text-2);
    font-size: 13px;
    text-align: left;
    transition:
      background 140ms var(--ease),
      color 140ms var(--ease);
  }

  .task-row:hover {
    background: color-mix(in srgb, var(--text) 4%, transparent);
    color: var(--text);
  }

  .task.is-active .task-row {
    background: transparent;
    color: var(--text);
  }

  .task-title {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .task-note {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .task-pull {
    position: relative;
    display: flex;
    flex: none;
  }

  .watch-dot {
    position: absolute;
    top: -2px;
    right: -2px;
    width: 4px;
    height: 4px;
    border-radius: 50%;
    background: currentColor;
  }

  .task-status {
    display: grid;
    place-items: center;
    width: 16px;
    height: 16px;
    flex: none;
    font-size: 12px;
    font-weight: 600;
    line-height: 1;
    white-space: nowrap;
  }

  .task-status.done {
    color: var(--success);
  }

  .task-status.review {
    color: var(--warning);
  }

  .task-status.stopped {
    color: var(--muted);
  }

  .task-status.error {
    color: var(--error);
  }

  .task-status.waiting,
  .task-status.interrupted {
    color: var(--warning);
  }

  .task-rename {
    grid-column: 1 / -1;
    width: 100%;
    height: var(--task-row-height, var(--control-h));
    margin: 0;
    padding: 0 9px;
    border: 0;
    border-radius: calc(7px * var(--round));
    outline: 1px solid var(--primary);
    background: var(--bg);
    color: var(--text);
    font-size: 13px;
  }

  @media (pointer: coarse) {
    .task-row, .task-rename { min-height: var(--control-h); }
  }
</style>
