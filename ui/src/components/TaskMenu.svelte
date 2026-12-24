<script lang="ts">
  import { computers } from "../lib/computers/store.svelte";
  import { requestAgent } from "../lib/desktop";
  import { t } from "../lib/i18n.svelte";
  import { toast } from "../lib/toast.svelte";
  import type { Task } from "../lib/types";
  import MoveChat from "./computers/MoveChat.svelte";
  import Dialog from "./Dialog.svelte";
  import FloatingMenu from "./FloatingMenu.svelte";
  import Icon from "./Icon.svelte";

  let { task, open = $bindable(false), editing, onRename, onDelete, onBeside }: {
    task: Task;
    open: boolean;
    editing: boolean;
    onRename: () => void;
    onDelete: (id: string) => void;
    /** Set when this chat can be opened in a tab beside the one on screen. */
    onBeside?: (() => void) | undefined;
  } = $props();

  const id = $props.id();
  const menuId = `${id}-actions`;
  const label = $derived(t("Actions: {0}", [task.title]));
  const running = $derived(task.status === "working");
  /** A chat that works or waits for an answer stays where it is. */
  const held = $derived(running || task.status === "waiting");
  const movable = $derived(
    computers.any && !task.lineId && !task.moved && task.at !== undefined && task.at.location !== "server",
  );
  let moving = $state(false);
  let trigger = $state<HTMLButtonElement>();
  let confirming = $state(false);
  let opener = $state<HTMLElement>();
  let menuFocus = $state<"first" | "last">("first");

  export function show(from?: HTMLElement, last = false): void {
    opener = from ?? trigger;
    menuFocus = last ? "last" : "first";
    open = true;
  }

  export function restoreFocus(): void {
    (opener?.isConnected ? opener : trigger)?.focus({ preventScroll: true });
  }

  function close(restore = true): void {
    open = false;
    if (restore) restoreFocus();
  }

  function fork(): void {
    close();
    window.dispatchEvent(new CustomEvent("flecten:task-fork", { detail: { id: task.id } }));
  }

  function move(): void {
    if (held) return;
    close();
    moving = true;
  }

  async function exportTask(): Promise<void> {
    close();
    try {
      const response = await requestAgent({ type: "sessions.export", id: task.id });
      if (!response.ok || !response.exported) throw new Error(response.error ?? t("Could not save history"));
      toast.show(t("History saved: {0}", [response.exported.path]));
    } catch (error) { toast.error(error instanceof Error ? error.message : String(error)); }
  }

  function requestDelete(): void {
    if (running) return;
    close();
    confirming = true;
  }

  function confirmDelete(): void {
    if (running || !confirming) return;
    confirming = false;
    onDelete(task.id);
  }
</script>

<button
  class="task-more"
  hidden={editing}
  bind:this={trigger}
  type="button"
  aria-label={label}
  data-tooltip={open || confirming ? undefined : t("Actions")}
  aria-haspopup="menu"
  aria-expanded={open}
  aria-controls={open ? menuId : undefined}
  onclick={() => open ? close() : show()}
  oncontextmenu={(event) => { event.preventDefault(); show(); }}
  onkeydown={(event) => {
    if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      event.preventDefault();
      show(trigger, event.key === "ArrowUp");
    }
  }}
>
  <Icon name="more" size={16} />
</button>

{#if open}
  <FloatingMenu
    id={menuId}
    role="menu"
    anchor={trigger ?? null}
    {label}
    width={228}
    maxHeight={320}
    preferred="below"
    align="end"
    class="task-menu-pop"
    onClose={() => close(false)}
    menuOpener={opener}
    {menuFocus}
  >
    <div class="task-menu-list">
      {#if onBeside}
        <button class="task-menu-row" type="button" role="menuitem" tabindex="-1" onclick={() => { close(false); onBeside(); }}>
          <Icon name="panel-right" size={16} />{t("Open beside")}
        </button>
      {/if}
      <button class="task-menu-row" type="button" role="menuitem" tabindex="-1" onclick={() => { close(false); onRename(); }}>
        <Icon name="edit" size={16} />{t("Rename")}
      </button>
      <button class="task-menu-row" type="button" role="menuitem" tabindex="-1" onclick={fork}>
        <Icon name="branch" size={16} />{t("Fork")}
      </button>
      {#if movable}
        <button class="task-menu-row" type="button" role="menuitem" tabindex="-1" aria-disabled={held} aria-haspopup="dialog"
          aria-describedby={held ? `${id}-reason` : undefined} onclick={move}>
          <Icon name="computer" size={16} />{t("Continue on another computer")}
        </button>
      {/if}
      <button class="task-menu-row" type="button" role="menuitem" tabindex="-1" onclick={exportTask}>
        <Icon name="download" size={16} />{t("Export history")}
      </button>
      <hr />
      <button
        class="task-menu-row is-danger"
        type="button"
        role="menuitem"
        tabindex="-1"
        aria-disabled={running}
        aria-haspopup="dialog"
        aria-describedby={running ? `${id}-reason` : undefined}
        onclick={requestDelete}
      >
        <Icon name="trash" size={16} />{t("Delete")}
      </button>
      {#if running || (movable && held)}
        <p class="disabled-reason" id={`${id}-reason`}>{t("The task is still running. Stop it first")}</p>
      {/if}
    </div>
  </FloatingMenu>
{/if}

{#if moving && task.at}
  <MoveChat sessionId={task.id} from={task.at} title={task.title} onClose={() => (moving = false)} />
{/if}

{#if confirming}
  <Dialog
    title={t("Delete task?")}
    description={running ? `${task.title}. ${t("The task is still running. Stop it first")}` : task.title}
    onDismiss={() => confirming = false}
  >
    {#snippet actions()}
      <button class="st-btn st-btn--quiet" type="button" onclick={() => confirming = false}>{t("Cancel")}</button>
      <button class="st-btn st-btn--danger" type="button" disabled={running} onclick={confirmDelete}>{t("Delete")}</button>
    {/snippet}
  </Dialog>
{/if}

<style>
  .task-more {
    display: grid;
    place-items: center;
    width: max(var(--task-row-height, var(--control-h)), var(--control-sm-h));
    height: max(var(--task-row-height, var(--control-h)), var(--control-sm-h));
    border-radius: calc(7px * var(--round));
    color: var(--muted);
    transition: background-color var(--t-touch) var(--ease), color var(--t-touch) var(--ease),
      opacity var(--t-touch) var(--ease);
  }

  @media (hover: hover) and (pointer: fine) {
    :global(.task:not(.is-active, :hover, :focus-within)) .task-more[aria-expanded="false"] {
      opacity: 0;
    }
  }

  .task-more:hover,
  .task-more[aria-expanded="true"] {
    background: var(--raised-hover);
    color: var(--text);
  }

  .task-more:focus-visible, .task-menu-row:focus-visible {
    outline-offset: -2px;
  }

  .task-menu-list {
    flex: none;
    padding: 5px;
  }

  .task-menu-row {
    display: flex;
    align-items: center;
    gap: 10px;
    width: 100%;
    min-height: max(32px, var(--control-h));
    padding: 6px 8px;
    border-radius: calc(6px * var(--round));
    color: var(--text-body);
    font-size: 13px;
    font-weight: 500;
    line-height: 1.4;
    text-align: start;
    overflow-wrap: anywhere;
    transition: background-color var(--t-touch) var(--ease), color var(--t-touch) var(--ease);
  }

  .task-menu-row :global(.icon) { color: var(--text-2); }
  .task-menu-row:not(.is-danger):hover,
  :global(:root[data-focus-navigation="keyboard"]) .task-menu-row:not(.is-danger):focus-visible {
    background: var(--raised-hover);
    color: var(--text);
  }

  hr {
    height: 1px;
    margin: 5px 8px;
    border: 0;
    background: var(--line-strong);
  }

  .task-menu-row.is-danger, .task-menu-row.is-danger :global(.icon) {
    color: var(--error);
  }
  .is-danger[aria-disabled="false"]:hover,
  :global(:root[data-focus-navigation="keyboard"]) .is-danger[aria-disabled="false"]:focus-visible {
    background: color-mix(in srgb, var(--error) 10%, transparent);
  }

  .task-menu-row[aria-disabled="true"],
  .task-menu-row[aria-disabled="true"] :global(.icon) {
    background: transparent;
    color: var(--muted);
    cursor: default;
  }

  .disabled-reason {
    margin: 0 8px 6px 34px;
    color: var(--muted);
    font-size: 12px;
    line-height: 1.4;
  }
</style>
