<script lang="ts" module>
  import type { EditorIcon } from "../../../lib/atlas/editor-icons";
  export interface MenuItem {
    label: string;
    icon?: EditorIcon;
    hint?: string;
    /** Drawn as the block it makes, so a style menu shows what it offers. */
    look?: string;
    checked?: boolean;
    run?: () => void;
    items?: MenuItem[];
  }
</script>

<script lang="ts">
  import { HugeiconsIcon } from "@hugeicons/svelte";
  import { tick, untrack } from "svelte";
  import { icons } from "../../../lib/atlas/editor-icons";
  import { t } from "../../../lib/i18n.svelte";
  import FloatingMenu from "../../FloatingMenu.svelte";

  let { anchor, label, items, close }: {
    anchor: HTMLElement | null; label: string; items: MenuItem[]; close: () => void;
  } = $props();
  let sub = $state.raw<MenuItem>();
  let list: HTMLDivElement;
  const shown = $derived(sub?.items ?? items);

  async function open(next: MenuItem | undefined) {
    sub = next;
    await tick();
    list?.querySelector<HTMLButtonElement>('[role="menuitem"]')?.focus();
  }
  $effect(() => { items; untrack(() => (sub = undefined)); });
</script>

<FloatingMenu {anchor} {label} role="menu" preferred="below" width={220} maxHeight={360} onClose={close}>
  <div class="editor-menu" bind:this={list}>
    {#if sub}
      <button type="button" role="menuitem" tabindex="-1" onclick={() => open(undefined)}>
        <HugeiconsIcon icon={icons.back} size={15} aria-hidden="true" /><span>{t("Back")}</span>
      </button>
    {/if}
    {#each shown as item (item.label)}
      <button type="button" role="menuitem" tabindex="-1" aria-haspopup={item.items ? "menu" : undefined}
        class={item.look ? `look-${item.look}` : undefined} aria-current={item.checked ? "true" : undefined}
        onclick={() => { if (item.items) void open(item); else { close(); item.run?.(); } }}>
        {#if item.icon}<HugeiconsIcon icon={icons[item.icon]} size={15} aria-hidden="true" />{/if}
        <span>{item.label}</span>
        {#if item.hint}<small>{item.hint}</small>{/if}
        {#if item.checked}<HugeiconsIcon icon={icons.check} size={15} aria-hidden="true" />{/if}
      </button>
    {/each}
  </div>
</FloatingMenu>

<style>
  .editor-menu { display: flex; flex-direction: column; padding: 4px; min-height: 0; overflow-y: auto; }
  button {
    display: flex; align-items: center; gap: 10px; min-height: var(--control-h); padding: 4px 8px;
    border-radius: calc(6px * var(--round)); text-align: start; font-size: 13px; color: var(--text); flex: none;
  }
  button span { flex: 1; min-width: 0; }
  button small { color: var(--muted); font: 12px var(--mono); }
  button:hover, button:focus-visible { background: var(--raised-hover); }
  button[aria-current] { color: var(--accent-text); }
  .look-h1 span { font-size: 22px; font-weight: 700; letter-spacing: -0.01em; }
  .look-h2 span { font-size: 18px; font-weight: 650; }
  .look-h3 span { font-size: 15.5px; font-weight: 600; }
  .look-quote span { border-left: 3px solid var(--line-strong); padding-left: 8px; color: var(--text-2); }
</style>
