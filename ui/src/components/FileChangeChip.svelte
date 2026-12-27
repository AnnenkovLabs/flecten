<script lang="ts">
  import { t } from "../lib/i18n.svelte";
  import type { FileChange } from "../lib/types";
  import FileTypeBadge from "./FileTypeBadge.svelte";

  interface Props {
    file: FileChange;
    onOpen?: (() => void) | undefined;
  }

  let { file, onOpen }: Props = $props();
</script>

{#snippet content()}
  <FileTypeBadge kind={file.kind} />
  <span class="file-path">{file.path}</span>
  <span class="add">+{file.add}</span>
  {#if file.del}<span class="del">−{file.del}</span>{/if}
{/snippet}

{#if onOpen}
  <button class="file-change" type="button" data-tooltip={t("Open changes for {0}", [file.path])} onclick={onOpen}>
    {@render content()}
  </button>
{:else}
  <span class="file-change" data-tooltip={file.path}>
    {@render content()}
  </span>
{/if}

<style>
  .file-change {
    display: inline-flex;
    max-inline-size: 100%;
    min-inline-size: 0;
    align-items: center;
    gap: 6px;
    height: 26px;
    padding: 0 9px 0 7px;
    border-radius: calc(7px * var(--round));
    background: color-mix(in srgb, var(--text) 2%, transparent);
    box-shadow:
      0 0 0 1px rgba(255, 255, 255, 0.07),
      inset 0 1px 0 rgba(255, 255, 255, 0.055);
    color: var(--text-2);
    font-size: 12px;
    font-variant-numeric: tabular-nums;
    transition:
      background var(--t-touch) var(--ease),
      box-shadow var(--t-touch) var(--ease);
  }

  .file-path { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .add, .del { flex: none; }

  button.file-change:hover {
    background: color-mix(in srgb, var(--text) 4.5%, transparent);
    box-shadow:
      0 0 0 1px rgba(255, 255, 255, 0.12),
      inset 0 1px 0 rgba(255, 255, 255, 0.07);
  }
</style>
