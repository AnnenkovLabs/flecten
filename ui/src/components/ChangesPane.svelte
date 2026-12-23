<script lang="ts">
  import { tick } from "svelte";
  import { countLabel } from "../lib/format";
  import { t } from "../lib/i18n.svelte";
  import type { DiffFile as DiffFileType } from "../lib/types";
  import DiffFile from "./DiffFile.svelte";
  import { prefersReducedMotion } from "../lib/motion";
  import WorkspaceEmpty from "./WorkspaceEmpty.svelte";

  let { files, focusPath }: { files: DiffFileType[]; focusPath?: string | undefined } = $props();

  let container = $state<HTMLDivElement | null>(null);
  const adds = $derived(files.reduce((total, file) => total + file.add, 0));
  const dels = $derived(files.reduce((total, file) => total + (file.del ?? 0), 0));
  const fileLabel = $derived(`${countLabel(files.length, "file")}`);

  $effect(() => {
    const path = focusPath;
    if (!path || !container) return;
    void tick().then(() => {
      const slot = container?.querySelector<HTMLElement>(`[data-diff-path="${CSS.escape(path)}"]`);
      slot?.scrollIntoView({ block: "nearest", behavior: prefersReducedMotion() ? "auto" : "smooth" });
    });
  });
</script>

<div bind:this={container}>
{#if files.length === 0}
  <WorkspaceEmpty icon="branch" title={t("No changes yet")}
    description={t("Files and edits made by the agent in this task will appear here.")} />
{:else}
  <div class="pane-meta">
    <span>{fileLabel}</span>
    <span class="add">+{adds}</span>
    {#if dels}
      <span class="del">−{dels}</span>
    {/if}
  </div>
{/if}

{#each files as file (file.path)}
  <div class="diff-slot" class:is-focused={focusPath === file.path} data-diff-path={file.path}>
    <DiffFile {file} />
  </div>
{/each}
</div>

<style>
  .pane-meta {
    display: flex;
    align-items: center;
    gap: 8px;
    height: 44px;
    padding: 0 16px;
    color: var(--muted);
    font-size: 12px;
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
    font-weight: 500;
  }

  .diff-slot + .diff-slot {
    margin-top: 8px;
  }

  .diff-slot.is-focused {
    border-radius: calc(10px * var(--round));
    box-shadow: 0 0 0 1px color-mix(in srgb, var(--primary) 45%, transparent);
  }

</style>
