<script lang="ts">
  import { formatBytes } from "../../lib/composer/queue";
  import { t } from "../../lib/i18n.svelte";
  import type { MessageImage } from "../../lib/message-types";
  import Icon from "../Icon.svelte";

  interface Props {
    current: MessageImage | undefined;
    width: number;
    height: number;
    fileSize: number;
    activeIndex: number;
    total: number;
    disabled: boolean;
    copied: boolean;
    onCopy: () => void;
    onDownload: () => void;
    onClose: () => void;
  }

  let {
    current,
    width,
    height,
    fileSize,
    activeIndex,
    total,
    disabled,
    copied,
    onCopy,
    onDownload,
    onClose,
  }: Props = $props();
</script>

<header class="iv-head">
  <div class="iv-title-group">
    <Icon name="image" size={16} />
    <h2 class="iv-title">{current?.label ?? t("Image")}</h2>
    {#if current?.name && current.name !== current.label}
      <span class="iv-meta iv-filename" title={current.name}>{current.name}</span>
    {/if}
    {#if width > 0}
      <span class="iv-meta">{width} × {height}</span>
    {/if}
    {#if fileSize > 0}
      <span class="iv-meta">{formatBytes(fileSize)}</span>
    {/if}
    {#if total > 1}
      <span class="iv-counter">{activeIndex + 1} / {total}</span>
    {/if}
  </div>

  <div class="iv-head-actions">
    <button
      class="iv-pill-btn"
      type="button"
      {disabled}
      data-tooltip={`${t("Copy")} (Ctrl+C)`}
      onclick={onCopy}
    >
      <Icon name={copied ? "check" : "copy"} size={14} />
      <span>{copied ? t("Copied") : t("Copy")}</span>
    </button>
    <button
      class="iv-icon-btn"
      type="button"
      {disabled}
      aria-label={t("Save image")}
      data-tooltip={`${t("Save image")} (Ctrl+S)`}
      onclick={onDownload}
    >
      <Icon name="download" size={16} />
    </button>
    <button
      class="iv-icon-btn"
      type="button"
      aria-label={t("Close")}
      data-tooltip={`${t("Close")} (Esc)`}
      onclick={onClose}
    >
      <Icon name="x" size={16} />
    </button>
  </div>
</header>
