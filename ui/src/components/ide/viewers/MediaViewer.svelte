<script lang="ts">
  import { splitPath } from "../../../lib/file-text";
  import { t } from "../../../lib/i18n.svelte";
  import {
    formatDuration,
    formatFileSize,
    workspaceMediaUrl,
  } from "../../../lib/ide/media-url";
  import Icon from "../../Icon.svelte";
  import "./viewers.css";

  let {
    path,
    size,
    revision,
    kind,
    mime = "",
  }: {
    path: string;
    size: number;
    revision: number;
    kind: "video" | "audio";
    mime?: string;
  } = $props();

  const SPEEDS = [0.5, 1, 1.25, 1.5, 2] as const;

  let playbackRate = $state<number>(1);
  let duration = $state(0);
  let videoWidth = $state(0);
  let videoHeight = $state(0);
  let loadError = $state(false);
  let mediaEl = $state<HTMLMediaElement | null>(null);

  const src = $derived(workspaceMediaUrl(path, revision));
  const fileName = $derived(splitPath(path).name);

  $effect(() => {
    void src;
    loadError = false;
    duration = 0;
    videoWidth = 0;
    videoHeight = 0;
  });

  $effect(() => {
    if (mediaEl) mediaEl.playbackRate = playbackRate;
  });
</script>

<div class="viewer-root">
  <div class="viewer-bar">
    <span class="viewer-meta">{t("Speed")}</span>
    {#each SPEEDS as speed (speed)}
      <button
        class="viewer-btn"
        class:active={playbackRate === speed}
        type="button"
        onclick={() => (playbackRate = speed)}
      >
        {speed}x
      </button>
    {/each}
    <span class="viewer-bar-spacer"></span>
    {#if kind === "video" && videoWidth > 0 && videoHeight > 0}
      <span class="viewer-meta">{videoWidth} × {videoHeight}</span>
    {/if}
    {#if duration > 0}
      <span class="viewer-meta">{formatDuration(duration)}</span>
    {/if}
    {#if mime}
      <span class="viewer-meta">{mime}</span>
    {/if}
    <span class="viewer-meta">{formatFileSize(size)}</span>
  </div>

  {#if loadError}
    <div class="viewer-empty" role="alert">
      <p>{t("Could not play this media file. The codec may not be supported.")}</p>
    </div>
  {:else if kind === "video"}
    <div class="video-stage">
      <!-- svelte-ignore a11y_media_has_caption -->
      <video
        bind:this={mediaEl}
        {src}
        controls
        playsinline
        preload="metadata"
        onloadedmetadata={(event) => {
          const el = event.currentTarget as HTMLVideoElement;
          duration = el.duration;
          videoWidth = el.videoWidth;
          videoHeight = el.videoHeight;
          el.playbackRate = playbackRate;
        }}
        onerror={() => {
          loadError = true;
        }}
      ></video>
    </div>
  {:else}
    <div class="audio-stage">
      <div class="audio-card">
        <div class="audio-header">
          <div class="audio-badge" aria-hidden="true">
            <Icon name="mic" size={22} />
          </div>
          <div class="audio-title">
            <h2>{fileName}</h2>
            <p>
              {mime || "Audio"}
              {#if duration > 0} · {formatDuration(duration)}{/if}
              · {formatFileSize(size)}
            </p>
          </div>
        </div>
        <audio
          bind:this={mediaEl}
          {src}
          controls
          preload="metadata"
          onloadedmetadata={(event) => {
            const el = event.currentTarget as HTMLAudioElement;
            duration = el.duration;
            el.playbackRate = playbackRate;
          }}
          onerror={() => {
            loadError = true;
          }}
        ></audio>
      </div>
    </div>
  {/if}
</div>
