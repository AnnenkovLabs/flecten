<script lang="ts">
  import { t } from "../../lib/i18n.svelte";
  import { formatBytes } from "../../lib/composer/queue";
  import type { Attachment, AttachmentKind } from "../../lib/composer/types";
  import Icon from "../Icon.svelte";
  import "./composer.css";

  interface Props {
    attachments: readonly Attachment[];
    disabled?: boolean;
    onRemove: (id: string) => void;
    onOpenImage?: ((attachment: Attachment) => void) | undefined;
  }

  let { attachments, disabled = false, onRemove, onOpenImage }: Props = $props();

  const kindLabels: Record<AttachmentKind, string> = $derived({
    audio: t("Audio"),
    image: t("Image"),
    pdf: "PDF",
    text: t("Text"),
    folder: t("Folder"),
    file: t("File"),
  });
</script>

{#if attachments.length > 0}
  <div class="lh-attachments">
    <div class="lh-attachment-list" role="list" aria-label={t("Attachments")}>
      {#each attachments as attachment (attachment.id)}
        {@const labels = attachment.inlineImageLabels}
        {@const kindLabel = labels?.length === 1 ? labels[0] : kindLabels[attachment.kind]}
        {@const canOpenImage = Boolean(onOpenImage && attachment.kind === "image" && (attachment.path || attachment.previewUrl))}
        <div class="lh-attachment" role="listitem">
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
                {#if attachment.previewUrl}
                  <img src={attachment.previewUrl} alt="" />
                {:else}
                  <Icon name="image" size={17} />
                {/if}
              </span>
              <span class="lh-att-body">
                <span class="lh-att-name">{attachment.name}</span>
                <span class="lh-att-meta">{`${kindLabel} · ${formatBytes(attachment.size)}`}</span>
              </span>
            </button>
          {:else}
            <span class="lh-att-thumb">
              {#if attachment.kind === "image" && attachment.previewUrl}
                <img src={attachment.previewUrl} alt="" />
              {:else}
                <Icon name={attachment.kind === "folder" ? "folder" : "file"} size={17} />
              {/if}
            </span>
            <span class="lh-att-body">
              <span class="lh-att-name" data-tooltip={attachment.name}>{attachment.name}</span>
              <span class="lh-att-meta" data-tooltip={labels && labels.length > 1 ? labels.join(", ") : undefined}>
                {attachment.kind === "folder"
                  ? kindLabel
                  : `${kindLabel} · ${formatBytes(attachment.size)}`}
              </span>
            </span>
          {/if}
          <button
            class="lh-icon-button lh-att-remove"
            type="button"
            data-tooltip={t("Remove {0}", [attachment.name])}
            aria-label={t("Remove {0}", [attachment.name])}
            {disabled}
            onclick={() => onRemove(attachment.id)}
          >
            <Icon name="x" size={14} />
          </button>
        </div>
      {/each}
    </div>


  </div>
{/if}
