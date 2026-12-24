<script lang="ts">
  import { untrack } from "svelte";
  import type { Dock } from "../../lib/dock/dock.svelte";
  import { t } from "../../lib/i18n.svelte";
  import GitDiff from "../ide/GitDiff.svelte";
  import SourceControl from "../ide/SourceControl.svelte";

  let { dock, visible }: { dock: Dock; visible: boolean } = $props();

  const git = $derived(dock.run.ide.git);
  let width = $state(0);
  const narrow = $derived(width < 620);
  const busy = $derived(dock.run.busy);
  const project = $derived(dock.run.info?.cwd);

  async function refresh(): Promise<void> {
    await git.refresh();
    if (git.diff) await git.show(git.diff.path, git.diff.staged);
  }
  // On show, and again when a run starts or ends while it is on screen.
  $effect(() => {
    if (!visible) return;
    void busy;
    if (project) untrack(() => void refresh());
  });
</script>

<div class="git-tab" class:narrow bind:clientWidth={width}>
  <div class="list" hidden={narrow && !!git.diff}>
    <SourceControl {git} onDiff={(path, staged) => void git.show(path, staged)} />
  </div>
  {#if git.diff}
    {@const path = git.diff.path}
    <GitDiff diff={git.diff} back={narrow} onEdit={() => dock.open(`file:${path}`)} onClose={() => (git.diff = null)} />
  {:else if !narrow}
    <p>{t("Select a file to view changes.")}</p>
  {/if}
</div>

<style>
  .git-tab { display: flex; flex: 1; width: 100%; height: 100%; min-width: 0; min-height: 0; overflow: hidden; }
  .list { display: flex; flex: none; flex-direction: column; width: 240px; min-height: 0; border-inline-end: 1px solid var(--line); }
  .list > :global(*) { flex: 1; }
  .narrow .list { flex: 1; width: auto; min-width: 0; border: 0; }
  .list[hidden] { display: none; }
  p { flex: 1; min-width: 0; padding: 24px; color: var(--muted); font-size: 13px; }
</style>
