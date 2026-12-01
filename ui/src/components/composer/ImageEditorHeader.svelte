<script lang="ts">
  import { t } from "../../lib/i18n.svelte";
  import { formatBytes } from "../../lib/composer/queue";
  import type { ImageEditorState } from "../../lib/image-editor/state.svelte";
  import type { ImageTarget } from "../../lib/image-editor/types";
  import Icon from "../Icon.svelte";

  interface Props {
    target: ImageTarget;
    editor: ImageEditorState;
    width: number;
    height: number;
    fileSize: number;
    loading: boolean;
    saving: boolean;
    copied: boolean;
    hasError: boolean;
    onCopy: () => void;
    onSave: () => void;
    onClose: () => void;
  }

  let {
    target, editor, width, height, fileSize, loading, saving, copied, hasError,
    onCopy, onSave, onClose,
  }: Props = $props();

  const zoomPercent = $derived(Math.round(editor.zoom * 100));
</script>

<header class="ie-head">
  <div class="ie-title-group">
    <Icon name="image" size={16} />
    <h2 class="ie-title" title={target.name}>{target.label}</h2>
    {#if width > 0}
      <span class="ie-meta">{width} × {height}</span>
    {/if}
    {#if fileSize > 0}
      <span class="ie-meta">{formatBytes(fileSize)}</span>
    {/if}
  </div>

  <div class="ie-head-actions">
    {#if editor.mode === "view"}
      <div class="ie-zoom-group">
        <button class="ie-icon-btn" type="button" aria-label={t("Zoom out")} title={t("Zoom out")} onclick={() => editor.setZoom(editor.zoom / 1.25)}>
          <Icon name="zoom-out" size={16} />
        </button>
        <button class="ie-zoom-pill" type="button" title={t("Reset zoom")} onclick={() => editor.resetZoom()}>
          {zoomPercent}%
        </button>
        <button class="ie-icon-btn" type="button" aria-label={t("Zoom in")} title={t("Zoom in")} onclick={() => editor.setZoom(editor.zoom * 1.25)}>
          <Icon name="zoom-in" size={16} />
        </button>
      </div>
      <button class="ie-pill-btn" type="button" disabled={loading || hasError} onclick={onCopy}>
        <Icon name={copied ? "check" : "copy"} size={14} />
        <span>{copied ? t("Copied") : t("Copy")}</span>
      </button>
      <button class="ie-pill-btn is-primary" type="button" disabled={loading || hasError} onclick={() => editor.enterEdit()}>
        <Icon name="edit" size={14} />
        <span>{t("Edit")}</span>
      </button>
      <button class="ie-icon-btn" type="button" aria-label={t("Close")} title={t("Close")} onclick={onClose}>
        <Icon name="x" size={16} />
      </button>
    {:else}
      <button class="ie-icon-btn" type="button" disabled={!editor.canUndo} aria-label={t("Undo")} title={t("Undo")} onclick={() => editor.undo()}>
        <Icon name="undo" size={16} />
      </button>
      <button class="ie-icon-btn" type="button" disabled={!editor.canRedo} aria-label={t("Redo")} title={t("Redo")} onclick={() => editor.redo()}>
        <Icon name="redo" size={16} />
      </button>
      <button class="ie-pill-btn" type="button" disabled={!editor.dirty} onclick={() => editor.resetAll()}>
        <span>{t("Reset")}</span>
      </button>
      <button
        class="ie-pill-btn"
        type="button"
        disabled={saving}
        onclick={() => {
          if (!editor.dirty) editor.exitEdit();
          else onClose();
        }}
      >
        <span>{t("Cancel")}</span>
      </button>
      <button class="ie-pill-btn is-primary" type="button" disabled={saving || loading} onclick={onSave}>
        <Icon name="check" size={14} />
        <span>{saving ? t("Saving…") : t("Done")}</span>
      </button>
    {/if}
  </div>
</header>
