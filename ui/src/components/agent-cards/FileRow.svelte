<script lang="ts">
  import { onMount } from "svelte";
  import type { FileCardItem } from "../../../../shared/agent-cards";
  import { getDesktop, requestAgent, revealPath } from "../../lib/desktop";
  import { fileViewer } from "../../lib/file-viewer.svelte";
  import { formatBytes } from "../../lib/composer/queue";
  import { t } from "../../lib/i18n.svelte";
  import { loadMessageImage } from "../../lib/image-viewer/media";
  import type { MessageImage } from "../../lib/message-types";
  import { browser } from "../../lib/remote/state.svelte";
  import { toast } from "../../lib/toast.svelte";
  import CopyButton from "../CopyButton.svelte";
  import Icon from "../Icon.svelte";

  interface Props {
    file: FileCardItem;
    image?: MessageImage | undefined;
    sessionId: string | undefined;
    onOpenImage?: (() => void) | undefined;
  }
  let { file, image, sessionId, onOpenImage }: Props = $props();

  let thumbnail = $state("");
  /** Why the file cannot be opened now, in the core's own words. */
  let missing = $state("");
  const canReveal = $derived(!browser && !file.outside && Boolean(getDesktop()?.revealPath));

  onMount(() => void check());

  async function check(): Promise<void> {
    try {
      if (image) thumbnail = (await loadMessageImage(image, sessionId)).src;
      else if (!file.outside) {
        const response = await requestAgent({ type: "files.read", path: file.path }, 15_000);
        if (!response.ok) missing = response.error ?? t("The file is no longer available");
      }
    } catch (error) {
      missing =
        !image && error instanceof Error ? error.message : t("The file is no longer available");
    }
  }

  function open(): void {
    if (image && onOpenImage) onOpenImage();
    else void fileViewer.open(file.path);
  }
</script>

<li class="agent-row">
  {#if thumbnail && onOpenImage}
    <button class="agent-icon agent-thumbnail" type="button" aria-label={t("Open {0}", [file.name])} onclick={onOpenImage}>
      <img src={thumbnail} alt="" />
    </button>
  {:else}
    <span class="agent-icon" aria-hidden="true"><Icon name={image ? "image" : "file"} size={18} /></span>
  {/if}
  <div class="agent-text">
    <p class="agent-title">{file.name}</p>
    {#if missing}
      <p class="agent-meta is-error is-clamped" role="status" data-tooltip={missing}>{missing}</p>
    {:else}
      <p class="agent-meta">{formatBytes(file.bytes)} · {file.shown}</p>
    {/if}
  </div>
  <div class="agent-actions">
    {#if canReveal && !missing}
      <button class="st-icon-btn" type="button" aria-label={t("Open in file manager")} data-tooltip={t("Open in file manager")} onclick={() => void revealPath(file.path).catch((error) => toast.error(error instanceof Error ? error.message : String(error)))}>
        <Icon name="folder" size={15} />
      </button>
    {/if}
    {#if missing || (file.outside && !image)}
      <CopyButton text={file.path} label={t("Copy path")} />
    {:else if !file.outside || onOpenImage}
      <button class="st-btn" type="button" onclick={open}>{t("Open")}</button>
    {/if}
  </div>
</li>

<style>
  .agent-thumbnail {
    width: 40px;
    height: 40px;
    padding: 0;
    overflow: hidden;
    border-radius: calc(6px * var(--round));
    cursor: zoom-in;
  }

  .agent-thumbnail:focus-visible {
    outline: 2px solid var(--primary);
    outline-offset: 1px;
  }

  img {
    width: 100%;
    height: 100%;
    border-radius: inherit;
    outline: 1px solid color-mix(in srgb, var(--text) 10%, transparent);
    outline-offset: -1px;
    object-fit: cover;
  }
</style>
