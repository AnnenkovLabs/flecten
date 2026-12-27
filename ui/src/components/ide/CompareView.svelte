<script lang="ts">
  import { onMount } from "svelte";
  import { t } from "../../lib/i18n.svelte";
  import { editorLanguage } from "../../lib/ide/editor";
  import { acquireModel } from "../../lib/ide/model-store";
  import { initMonaco } from "../../lib/ide/monaco";
  import type { AgentFilePreview } from "../../lib/types";

  let {
    path,
    disk,
    text,
    tabSize,
    onChange,
    onKeep,
    onClose,
  }: {
    path: string;
    disk: AgentFilePreview;
    text: string;
    tabSize: number;
    onChange: (text: string) => void;
    /** Absent when the disk's version cannot be written over. */
    onKeep: (() => void) | undefined;
    onClose: () => void;
  } = $props();

  let host: HTMLDivElement;

  onMount(() => {
    const monaco = initMonaco();
    const original = monaco.editor.createModel(disk.text, editorLanguage(path).id);
    // The document's own model, so that what is taken over from the disk is what gets saved.
    const modified = acquireModel(path, text, tabSize);
    const editor = monaco.editor.createDiffEditor(host, {
      automaticLayout: true,
      originalEditable: false,
      renderMarginRevertIcon: true,
    });
    editor.setModel({ original, modified });
    const changes = modified.onDidChangeContent(() => onChange(modified.getValue()));
    return () => {
      changes.dispose();
      editor.dispose();
      original.dispose();
    };
  });
</script>

<div class="file-notice">
  {t("On disk on the left, your text on the right.")}
  {#if onKeep}<button type="button" onclick={onKeep}>{t("Keep my version")}</button>{/if}
  <button type="button" onclick={onClose}>{t("Close comparison")}</button>
</div>
<div class="compare" bind:this={host}></div>

<style>
  .compare {
    flex: 1;
    min-width: 0;
    min-height: 0;
  }
</style>
