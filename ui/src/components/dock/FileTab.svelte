<script module lang="ts">
  import type { IdeWorkspace } from "../../lib/ide.svelte";

  const guarded = new WeakSet<IdeWorkspace>();
  /** The IDE screen may never have been entered, and then nothing else holds back a reload. */
  function guardUnsaved(ide: IdeWorkspace): void {
    if (guarded.has(ide)) return;
    guarded.add(ide);
    window.addEventListener("beforeunload", (event) => {
      if (!ide.dirty) return;
      event.preventDefault();
      event.returnValue = "";
    });
  }
</script>

<script lang="ts">
  import { onMount, untrack } from "svelte";
  import type { Dock } from "../../lib/dock/dock.svelte";
  import { parseItem } from "../../lib/dock/surface-id";
  import { t } from "../../lib/i18n.svelte";
  import { isDirty } from "../../lib/ide-document";
  import { lazyComponent } from "../../lib/lazy-component.svelte";
  import DiscardDialog from "../ide/DiscardDialog.svelte";

  let { path, dock, visible }: { path: string; dock: Dock; visible: boolean } = $props();

  const ide = $derived(dock.run.ide);
  const file = $derived(ide.tabs.find((tab) => tab.path === path));
  const front = $derived(visible && !ide.onScreen);
  const editor = lazyComponent(() => file, () => import("../ide/EditorDocument.svelte"));
  let project: string | undefined;

  // Reads the file when the tab is shown. A tab about to leave with its project reads nothing.
  $effect(() => {
    const cwd = dock.run.info?.cwd;
    if (!cwd || !front || file) return;
    project ??= cwd;
    if (cwd === project) untrack(() => void ide.load(path));
  });

  $effect(() => {
    if (file && isDirty(file)) untrack(() => dock.workspace.keepDockTab(`file:${path}`));
  });

  onMount(() => {
    ide.layout.restore();
    guardUnsaved(ide);
    ide.renamed = (from, to) => {
      for (const tab of [...dock.workspace.dockTabs]) {
        const item = parseItem(tab);
        if (item?.kind !== "file") continue;
        if (item.key !== from && !item.key.startsWith(`${from}/`)) continue;
        dock.workspace.renameDockTab(tab, `file:${to}${item.key.slice(from.length)}`);
      }
    };
  });
</script>

<div class="file-tab">
  {#if file && editor.current}
    <editor.current
      {ide}
      document={file}
      action={null}
      autofocus={false}
      focused={front}
      onFocus={() => {}}
      onCursor={(line) => (ide.cursor = { path, line })}
    />
  {:else}
    <p role="status">{t("Opening file…")}</p>
  {/if}
</div>
{#if front && ide.pending}
  <DiscardDialog path={ide.pending.path} onResolve={(choice) => void ide.resolvePending(choice)} />
{/if}

<style>
  .file-tab { display: grid; grid-template: minmax(0, 1fr) / minmax(0, 1fr); flex: 1; width: 100%; height: 100%; min-width: 0; min-height: 0; overflow: hidden; }
  p { padding: 24px; color: var(--muted); font-size: 13px; }
</style>
