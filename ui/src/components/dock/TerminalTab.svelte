<script lang="ts">
  import { untrack } from "svelte";
  import type { Dock } from "../../lib/dock/dock.svelte";
  import { fileViewer } from "../../lib/file-viewer.svelte";
  import { t } from "../../lib/i18n.svelte";
  import { lazyComponent } from "../../lib/lazy-component.svelte";
  import Icon from "../Icon.svelte";

  let { id, dock, visible }: { id: string; dock: Dock; visible: boolean } = $props();

  const store = $derived(dock.run.terminals);
  const tab = $derived(store.tabs.find((terminal) => terminal.id === id));
  const viewport = lazyComponent(() => visible, () => import("../terminal/TerminalViewport.svelte"));

  // Selecting it clears the unread mark, and the workbench then opens on the same shell.
  $effect(() => {
    if (visible) untrack(() => store.select(id));
  });
</script>

<div class="terminal-tab">
  {#if tab?.owner === "agent"}
    <p><Icon name="spark" size={13} />{t("Agent PTY")}</p>
  {/if}
  {#if tab && viewport.current}
    <viewport.current
      {store}
      {tab}
      active={visible}
      findToken={0}
      onOpenFile={(path, line) => void fileViewer.open(path, line)}
      onNewTab={() => void dock.newTerminal()}
    />
  {/if}
</div>

<style>
  .terminal-tab { display: flex; flex: 1; flex-direction: column; width: 100%; height: 100%; min-width: 0; min-height: 0; overflow: hidden; container: term-box / inline-size; }
  p { display: flex; flex: none; align-items: center; gap: 6px; height: 32px; padding-inline: 12px; border-bottom: 1px solid var(--line); color: var(--muted); font-size: 12px; }
  .terminal-tab :global(.term-status-bar) { padding-block: 2px; }
</style>
