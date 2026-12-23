<script lang="ts">
  import type { AgentCard, FileCardItem } from "../../../../shared/agent-cards";
  import { t } from "../../lib/i18n.svelte";
  import type { MessageImage } from "../../lib/message-types";
  import FileRow from "./FileRow.svelte";
  import "./cards.css";

  interface Props {
    card: Extract<AgentCard, { kind: "file_cards" }>;
    sessionId: string | undefined;
    onOpenImage?: ((images: readonly MessageImage[], index: number) => void) | undefined;
  }
  let { card, sessionId, onOpenImage }: Props = $props();

  const picture = (file: FileCardItem): MessageImage | undefined =>
    file.mediaType
      ? { path: file.path, label: file.name, name: file.name, mediaType: file.mediaType, bytes: file.bytes }
      : undefined;
  const images = $derived(card.files.flatMap((file) => picture(file) ?? []));
</script>

<section class="agent-card feedback-surface" data-feedback="neutral" aria-label={t("Files")}>
  {#if card.caption}<p class="agent-lead">{card.caption}</p>{/if}
  <ul>
    {#each card.files as file (file.path)}
      {@const index = images.findIndex((image) => image.path === file.path)}
      <FileRow {file} {sessionId} image={images[index]} onOpenImage={onOpenImage && index >= 0 ? () => onOpenImage?.(images, index) : undefined} />
    {/each}
  </ul>
</section>
