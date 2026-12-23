<script lang="ts">
  import "../sidebar-menu.css";
  import { computerStatus, needsDecision, waitingChats } from "../../lib/computers/status";
  import { computers } from "../../lib/computers/store.svelte";
  import { t } from "../../lib/i18n.svelte";
  import type { SettingsSectionId } from "../../lib/settings/sections";
  import FloatingMenu from "../FloatingMenu.svelte";
  import Icon from "../Icon.svelte";

  let { chosen, onChoose, onOpenSettings }: {
    /** "" for every computer, "local" for this one, else a computer id. */
    chosen: string;
    onChoose: (id: string) => void;
    onOpenSettings: (section: SettingsSectionId) => void;
  } = $props();

  const id = $props.id();
  let open = $state(false);
  let menuFocus = $state<"first" | "last">("first");
  let trigger = $state<HTMLButtonElement>();

  const label = $derived(
    chosen === "local" ? t("This computer") : (computers.find(chosen)?.name ?? t("All computers")),
  );
  // An unreachable computer cannot tell what still waits there.
  const waiting = $derived(
    computers.list.reduce(
      (sum, computer) =>
        sum + (computer.status === "online" ? waitingChats(computers.activity(computer.id)) : 0),
      0,
    ),
  );
  const choices = $derived(!open ? [] : [
    { id: "", name: t("All computers"), note: "", needs: false },
    { id: "local", name: t("This computer"), note: computers.self, needs: false },
    ...computers.list.map((computer) => ({
      id: computer.id,
      name: computer.name,
      note: computerStatus(computer, computers.activity(computer.id)),
      needs: computer.status === "online" && waitingChats(computers.activity(computer.id)) > 0,
    })),
  ]);

  function show(last = false): void {
    menuFocus = last ? "last" : "first";
    open = true;
  }
  function close(): void {
    open = false;
    trigger?.focus({ preventScroll: true });
  }
  function pick(run: () => void): void {
    close();
    run();
  }
</script>

<button
  class="computers-row"
  type="button"
  bind:this={trigger}
  aria-haspopup="menu"
  aria-expanded={open}
  aria-controls={open ? id : undefined}
  aria-label={waiting ? `${label}, ${needsDecision(waiting)}` : undefined}
  onclick={() => (open ? close() : show())}
  onkeydown={(event) => {
    if (event.key !== "ArrowDown" && event.key !== "ArrowUp") return;
    event.preventDefault();
    show(event.key === "ArrowUp");
  }}
>
  <span class="row-icon" aria-hidden="true"><Icon name="computer" size={15} /></span>
  <span class="label">{label}</span>
  <span class="row-icon" aria-hidden="true"><Icon name="chevron-down" size={12} /></span>
  {#if waiting}<span class="waiting" data-tooltip={needsDecision(waiting)}>{waiting}</span>{/if}
</button>

{#if open}
  <FloatingMenu {id} role="menu" label={t("Computers")} anchor={trigger ?? null} menuOpener={trigger} {menuFocus}
    width={260} maxHeight={420} preferred="below" onClose={() => (open = false)}>
    <div class="sidebar-action-list">
      {#each choices as choice (choice.id)}
        <button type="button" role="menuitemradio" aria-checked={chosen === choice.id} tabindex="-1"
          onclick={() => pick(() => onChoose(choice.id))}>
          <span class="choice">
            <span>{choice.name}</span>
            {#if choice.note}<span class="note" class:needs={choice.needs}>{choice.note}</span>{/if}
          </span>
          {#if chosen === choice.id}<Icon name="check" size={13} />{/if}
        </button>
      {/each}
      <hr />
      <button type="button" role="menuitem" tabindex="-1" onclick={() => pick(() => onOpenSettings("computers"))}>
        <Icon name="plus" size={16} />{t("Add a computer")}
      </button>
      <button type="button" role="menuitem" tabindex="-1" onclick={() => pick(() => onOpenSettings("computers"))}>
        <Icon name="settings" size={16} />{t("Computer settings")}
      </button>
    </div>
  </FloatingMenu>
{/if}

<style>
  .computers-row {
    display: flex;
    align-items: center;
    gap: 8px;
    flex: none;
    min-width: 0;
    height: max(var(--side-row-h, 30px), var(--control-sm-h));
    padding: 0 8px;
    border-radius: calc(7px * var(--round));
    color: var(--text-2);
    font-size: 13px;
    font-weight: 500;
    text-align: start;
    transition: background var(--t-touch) var(--ease), color var(--t-touch) var(--ease);
  }
  .computers-row:hover,
  .computers-row[aria-expanded="true"] {
    background: color-mix(in srgb, var(--text) 5%, transparent);
    color: var(--text);
  }
  .computers-row:focus-visible { outline: 2px solid var(--primary); outline-offset: -2px; }
  .row-icon { display: grid; place-items: center; width: 16px; height: 16px; flex: none; color: var(--muted); }
  .label { min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .label + .row-icon { width: 12px; margin-inline-start: -4px; }
  .waiting {
    margin-inline-start: auto;
    color: var(--warning);
    font-size: 12px;
    font-weight: 600;
    font-variant-numeric: tabular-nums;
  }
  .choice { display: grid; flex: 1; min-width: 0; }
  .note { color: var(--muted); font-size: 12px; font-weight: 400; }
  .note.needs { color: var(--warning); }
</style>
