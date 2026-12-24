<script lang="ts">
  import { useLines } from "../../lib/lines/store.svelte";
  import { t } from "../../lib/i18n.svelte";
  import type { RunStore } from "../../lib/run.svelte";
  import { renameTask } from "../../lib/run-tasks";
  import { settings } from "../../lib/settings.svelte";
  import ComputerChip from "../computers/ComputerChip.svelte";
  import FloatingMenu from "../FloatingMenu.svelte";
  import Icon from "../Icon.svelte";
  import Connection from "./Connection.svelte";
  const lines=useLines();
  const owner=$derived(lines?.owner && lines.find(lines.owner));

  let { run, title, sheet, onMenu, onBack, onChanges }: {
    run: RunStore; title: string; sheet: boolean; onMenu: () => void; onBack: () => void; onChanges: () => void;
  } = $props();
  let anchor = $state<HTMLButtonElement>();
  let menu = $state(false);
  let editing = $state(false);
  let draft = $state("");
  const id = $props.id();
  function selectText(node:HTMLInputElement) { node.focus(); node.select(); }
  function commit() {
    if (!editing) return;
    editing = false;
    if (draft.trim() && draft.trim() !== run.title) void renameTask(run, {id:run.activeTask, title:draft.trim()});
  }
</script>

<header class="phone-head" data-harness-region="header">
  <button type="button" aria-label={sheet ? t("Back") : t("Show projects panel")} onclick={sheet ? onBack : onMenu}>
    <Icon name={sheet ? "back" : "menu"} size={20} />
  </button>
  {#if editing}
    <input class="st-input" aria-label={t("New task name")} maxlength="72" bind:value={draft}
      use:selectText onblur={commit} onkeydown={event => {
        if (event.key === "Enter") commit();
        if (event.key === "Escape") { event.preventDefault(); editing = false; }
      }}/>
  {:else}
    <h1>{title || t("New task")}{#if owner}<small> {t("Started by {0}",[owner.line.name])}</small>{/if}</h1>
  {/if}
  {#if run.front.computer}<ComputerChip computer={run.front.computer} />{/if}
  <Connection connected={run.connection === "ready"} quiet />
  {#if !sheet}
    <button type="button" bind:this={anchor} aria-label={t("Actions")} aria-expanded={menu} aria-haspopup="menu" onclick={() => menu = !menu}>
      <Icon name="more" size={20} />
    </button>
  {/if}
</header>
{#if menu && anchor}
  <FloatingMenu {id} role="menu" {anchor} menuOpener={anchor} label={t("Actions")} width={220}
    maxHeight={280} preferred="below" align="end" onClose={() => menu = false}>
    <div class="sidebar-action-list">
      {#if run.sessionId()}
        <button role="menuitem" tabindex="-1" onclick={() => { menu = false; draft = run.title; editing = true; }}><Icon name="edit" />{t("Rename")}</button>
        <button role="menuitem" tabindex="-1" onclick={() => { menu = false; onChanges(); }}><Icon name="file" />{t("Changes")}</button>
      {/if}
      {#if run.busy}
        <button role="menuitem" tabindex="-1" onclick={() => { menu = false; run.stop(); }}><Icon name="stop" />{t("Stop")}</button>
      {/if}
      <button role="menuitem" tabindex="-1" onclick={() => { menu = false; void settings.openPanel(); }}><Icon name="settings" />{t("Settings")}</button>
    </div>
  </FloatingMenu>
{/if}

<style>
  h1 small {color:var(--muted); font-size:12px; font-weight:400}
  .phone-head { display:flex; align-items:center; gap:4px; height:calc(52px + env(safe-area-inset-top)); padding:env(safe-area-inset-top) 4px 0; color:var(--text); background:var(--sidebar); }
  button { display:flex; align-items:center; justify-content:center; }
  h1, input { flex:1; min-width:0; font-size:16px; font-weight:500; white-space:nowrap; text-overflow:ellipsis; overflow:hidden; }
</style>
