<script lang="ts">
  import { t } from "../../lib/i18n.svelte";
  import { formatBytes } from "../../lib/composer/queue";
  import type { Attachment, AttachmentKind } from "../../lib/composer/types";
  import type { IconName } from "../../lib/icons";
  import { loadThumbnail, thumbnailOf } from "../../lib/composer/thumbnails.svelte";
  import Icon from "../Icon.svelte";
  import "./composer.css";

  interface Props {
    attachments: readonly Attachment[];
    disabled?: boolean;
    onRemove: (attachment: Attachment) => void;
    /** Files added again: their cards answer instead of a second copy. */
    repeated?: readonly string[];
    onOpenImage?: ((attachment: Attachment) => void) | undefined;
  }

  let { attachments, disabled = false, onRemove, onOpenImage, repeated = [] }: Props = $props();

  let list: HTMLElement;
  let shown = 0;

  const preview = (attachment: Attachment) =>
    attachment.previewUrl ?? (attachment.path ? thumbnailOf(attachment.path) : undefined);

  $effect(() => {
    for (const { kind, path, previewUrl } of attachments)
      if (kind === "image" && path && !previewUrl) void loadThumbnail(path);
  });
  // A new card comes into view even when the list is long enough to scroll.
  $effect(() => {
    if (attachments.length > shown) list.lastElementChild?.scrollIntoView({ block: "nearest" });
    shown = attachments.length;
  });
  $effect(() => {
    const again = new Set(repeated);
    const cards = [...list.querySelectorAll<HTMLElement>("[data-path]")].filter((card) => again.has(card.dataset.path ?? ""));
    cards[0]?.scrollIntoView({ block: "nearest" });
    for (const card of cards)
      card.animate({ boxShadow: ["inset 0 0 0 2px var(--primary)", "inset 0 0 0 1px var(--line)"] }, { duration: 900, easing: "ease-in" });
  });

  /** The size is unknown for a folder and for a picture known by its path alone. */
  const meta = ({ size }: Attachment, label: string | undefined) => (size ? `${label} · ${formatBytes(size)}` : label);

  const kindLabels: Record<AttachmentKind, string> = $derived({
    audio: t("Audio"),
    video: t("Video"),
    image: t("Image"),
    pdf: "PDF",
    text: t("Text"),
    folder: t("Folder"),
    file: t("File"),
  });
  const KIND_ICONS: Record<AttachmentKind, IconName> = {
    audio: "music", video: "film", image: "image", pdf: "file", text: "file", folder: "folder", file: "file",
  };
</script>

{#if attachments.length > 0}
  <div class="lh-attachments">
    <div class="lh-attachment-list" bind:this={list} role="list" aria-label={t("Attachments")}>
      {#each attachments as attachment (attachment.id)}
        {@const picture = attachment.kind === "image" ? preview(attachment) : undefined}
        {@const labels = attachment.inlineImageLabels}
        {@const kindLabel = labels?.length === 1 ? labels[0] : kindLabels[attachment.kind]}
        {@const canOpenImage = Boolean(onOpenImage && attachment.kind === "image" && (attachment.path || attachment.previewUrl) && !attachment.pending)}
        <div class="lh-attachment" class:is-image={attachment.kind === "image"} class:is-pending={attachment.pending} role="listitem" aria-busy={attachment.pending} data-path={attachment.path}>
          {#if canOpenImage}
            <button
              class="lh-att-open"
              type="button"
              {disabled}
              aria-label={t("View and edit {0}", [attachment.name])}
              data-tooltip={t("Click to view or edit")}
              onclick={() => onOpenImage?.(attachment)}
            >
              <span class="lh-att-thumb">
                {#if picture}
                  <img src={picture} alt="" />
                {:else}
                  <Icon name="image" size={17} />
                {/if}
              </span>
              <span class="lh-att-body">
                <span class="lh-att-name">{attachment.name}</span>
                <span class="lh-att-meta">{meta(attachment, kindLabel)}</span>
              </span>
            </button>
          {:else}
            <span class="lh-att-thumb">
              {#if picture}
                <img src={picture} alt="" />
              {:else}
                <Icon name={KIND_ICONS[attachment.kind]} size={17} />
              {/if}
            </span>
            <span class="lh-att-body">
              <span class="lh-att-name" data-tooltip={attachment.name}>{attachment.name}</span>
              <span class="lh-att-meta" data-tooltip={labels && labels.length > 1 ? labels.join(", ") : undefined}>
                {meta(attachment, kindLabel)}
              </span>
            </span>
          {/if}
          <button
            class="lh-icon-button lh-att-remove"
            type="button"
            data-tooltip={t("Remove {0}", [attachment.name])}
            aria-label={t("Remove {0}", [attachment.name])}
            disabled={disabled || attachment.pending}
            onclick={() => onRemove(attachment)}
          >
            <Icon name="x" size={14} />
          </button>
        </div>
      {/each}
    </div>
  </div>
  <span class="sr-only" role="status">{repeated.length ? t("Already attached") : ""}</span>
{/if}
