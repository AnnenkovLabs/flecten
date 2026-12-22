<script lang="ts">
  import { useLines } from "../lib/lines/store.svelte";
  import Picture from "./lines/Picture.svelte";
  import { t } from "../lib/i18n.svelte";
  import { tick } from "svelte";
  import { absoluteTime } from "../lib/ui-polish";
  import type { Task, TaskStatusKind } from "../lib/types";
  import TaskMenu from "./TaskMenu.svelte";
  import TaskStatusIcon from "./TaskStatusIcon.svelte";
  const lines = useLines();

  interface Props {
    task: Task;
    active: boolean;
    onSelect: (id: string) => void;
    onRename: (id: string, title: string) => void;
    onDelete: (id: string) => void;
    actions?: boolean;
  }

  let { task, active, onSelect, onRename, onDelete, actions = true }: Props = $props();
  const owner = $derived(task.lineId && lines?.find(task.lineId));

  const labels: Record<TaskStatusKind, string> = $derived({
    working: t("running"),
    done: t("done"),
    review: t("checking"),
    stopped: t("stopped"),
    error: t("error"),
    waiting: t("waiting"),
    interrupted: t("interrupted"),
  });

  let menu = $state<ReturnType<typeof TaskMenu>>();
  let input = $state<HTMLInputElement>();
  let editing = $state(false);
  let menuOpen = $state(false);
  let draft = $state("");

  function contextMenu(event: MouseEvent): void {
    if (!actions || !menu || !(event.currentTarget instanceof HTMLElement)) return;
    event.preventDefault();
    menu.show(event.currentTarget);
  }

  const statusLabel = $derived(labels[task.status]);
  const rowTitle = $derived(
    [task.title, [task.age, task.updatedAt ? absoluteTime(task.updatedAt) : ""].filter(Boolean).join(" · ")]
      .filter(Boolean)
      .join("\n"),
  );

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
  data-task-active={active ? "true" : undefined}
>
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
    aria-label={`${task.title}, ${statusLabel}`}
    data-tooltip={menuOpen ? undefined : rowTitle}
    oncontextmenu={contextMenu}
    onclick={() => onSelect(task.id)}
  >
    <span class="task-status {task.status}" data-tooltip={menuOpen ? undefined : statusLabel}>
      <TaskStatusIcon status={task.status} />
    </span>
    {#if owner}<Picture line={owner.line} size={16} />{/if}
    <span class="task-title">{task.title}</span>
  </button>
  {#if actions}
    <TaskMenu bind:this={menu} bind:open={menuOpen} {editing} {task} onRename={startRename} {onDelete} />
  {/if}
</div>

<style>
  .task {
    position: relative;
    z-index: 1;
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto;
    align-items: center;
    border-radius: 7px;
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
    border-radius: 6px;
    background: transparent;
    color: var(--text-2);
    font-size: 13px;
    text-align: left;
    transition:
      background 140ms var(--ease),
      color 140ms var(--ease);
  }

  .task-row:hover {
    background: rgba(240, 239, 237, 0.04);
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
    border-radius: 7px;
    outline: 1px solid var(--primary);
    background: var(--bg);
    color: var(--text);
    font-size: 13px;
  }

  @media (pointer: coarse) {
    .task-row, .task-rename { min-height: var(--control-h); }
  }
</style>
