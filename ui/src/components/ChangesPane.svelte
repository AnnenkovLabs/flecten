<script lang="ts">
  import { tick } from "svelte";
  import { countLabel } from "../lib/format";
  import { t } from "../lib/i18n.svelte";
  import type { DiffFile as DiffFileType } from "../lib/types";
  import DiffFile from "./DiffFile.svelte";
  import Icon from "./Icon.svelte";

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
      slot?.scrollIntoView({ block: "nearest", behavior: "smooth" });
    });
  });
</script>

<div bind:this={container}>
{#if files.length === 0}
  <div class="empty">
    <Icon name="branch" size={24} />
    <h2>{t("No changes yet")}</h2>
    <p>{t("Files and edits made by the agent in this task will appear here.")}</p>
    <span>{t("Continue working in the Conversation tab.")}</span>
  </div>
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
  }

  .diff-slot + .diff-slot {
    margin-top: 8px;
  }

  .diff-slot.is-focused {
    border-radius: 10px;
    box-shadow: 0 0 0 1px color-mix(in srgb, var(--primary) 45%, transparent);
  }

  .empty {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 12px;
    padding: 48px 24px;
    color: var(--muted);
    text-align: center;
  }

  .empty h2 { color: var(--text); font-size: 18px; font-weight: 500; }
  .empty p { max-width: 38ch; color: var(--text-2); font-size: 14px; }
  .empty span { font-size: 12px; }

</style>
