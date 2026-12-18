<script lang="ts">
  import { t } from "../../lib/i18n.svelte";
  import type { ImageViewerState } from "../../lib/image-viewer/state.svelte";
  import type { MessageImage } from "../../lib/message-types";
  import Icon from "../Icon.svelte";
  import "./image-lightbox-dock.css";

  interface Props {
    viewer: ImageViewerState;
    zoomLabel: string;
    isActualSize: boolean;
    disabled: boolean;
    images: readonly MessageImage[];
    activeIndex: number;
    thumbs: ReadonlyMap<number, string>;
    onZoomOut: () => void;
    onZoomIn: () => void;
    onResetZoom: () => void;
    onActualSize: () => void;
    onSelectImage: (index: number) => void;
  }

  let {
    viewer,
    zoomLabel,
    isActualSize,
    disabled,
    images,
    activeIndex,
    thumbs,
    onZoomOut,
    onZoomIn,
    onResetZoom,
    onActualSize,
    onSelectImage,
  }: Props = $props();
</script>

<div class="iv-bottom">
  {#if images.length > 1}
    <div class="iv-thumbs" role="tablist" aria-label={t("Message images")}>
      {#each images as img, index (index)}
        {@const thumbSrc = thumbs.get(index)}
        <button
          class="iv-thumb"
          class:is-active={index === activeIndex}
          type="button"
          role="tab"
          aria-selected={index === activeIndex}
          aria-label={img.label}
          data-tooltip={img.label}
          onclick={() => onSelectImage(index)}
        >
          {#if thumbSrc}
            <img src={thumbSrc} alt="" draggable="false" />
          {:else}
            <Icon name="image" size={14} />
          {/if}
        </button>
      {/each}
    </div>
  {/if}

  <div class="iv-dock" role="toolbar" aria-label={t("Image viewer controls")}>
    <div class="iv-group">
      <button
        class="iv-btn"
        type="button"
        {disabled}
        aria-label={t("Zoom out")}
        data-tooltip={`${t("Zoom out")} (-)`}
        onclick={onZoomOut}
      >
        <Icon name="zoom-out" size={16} />
      </button>
      <button
        class="iv-zoom-readout"
        type="button"
        {disabled}
        aria-label={t("Reset zoom")}
        data-tooltip={`${t("Fit to window")} (0)`}
        onclick={onResetZoom}
      >
        {zoomLabel}
      </button>
      <button
        class="iv-btn"
        type="button"
        {disabled}
        aria-label={t("Zoom in")}
        data-tooltip={`${t("Zoom in")} (+)`}
        onclick={onZoomIn}
      >
        <Icon name="zoom-in" size={16} />
      </button>
      <button
        class="iv-text-btn"
        class:is-active={isActualSize}
        type="button"
        {disabled}
        aria-pressed={isActualSize}
        data-tooltip={`${t("Actual size")} (1)`}
        onclick={onActualSize}
      >
        1:1
      </button>
    </div>

    <span class="iv-divider" aria-hidden="true"></span>

    <div class="iv-group">
      <button
        class="iv-text-btn is-loupe"
        class:is-active={viewer.loupeLocked}
        type="button"
        {disabled}
        aria-pressed={viewer.loupeLocked}
        data-tooltip={`${t("Magnifier loupe")} (L)`}
        onclick={() => viewer.toggleLoupeLock()}
      >
        <Icon name="search" size={15} />
        <span>{t("Loupe")}</span>
      </button>
      <button
        class="iv-btn"
        type="button"
        {disabled}
        aria-label={t("Toggle loupe shape")}
        data-tooltip={`${viewer.loupeShape === "circle" ? t("Square loupe") : t("Round loupe")} (S)`}
        onclick={() => viewer.toggleLoupeShape()}
      >
        <Icon name={viewer.loupeShape === "circle" ? "circle" : "square"} size={15} />
      </button>
      <button
        class="iv-text-btn"
        class:is-active={viewer.crispPixels}
        type="button"
        {disabled}
        aria-pressed={viewer.crispPixels}
        data-tooltip={`${t("Crisp pixels")} (P)`}
        onclick={() => {
          viewer.interacted = true;
          viewer.crispPixels = !viewer.crispPixels;
        }}
      >
        1px
      </button>
    </div>

    <span class="iv-divider" aria-hidden="true"></span>

    <div class="iv-group">
      <button
        class="iv-btn"
        type="button"
        {disabled}
        aria-label={t("Rotate 90 degrees")}
        data-tooltip={`${t("Rotate 90 degrees")} (R)`}
        onclick={() => viewer.rotate(90)}
      >
        <Icon name="rotate-cw" size={16} />
      </button>
      <button
        class="iv-btn"
        class:is-active={viewer.flipX}
        type="button"
        {disabled}
        aria-pressed={viewer.flipX}
        aria-label={t("Flip horizontally")}
        data-tooltip={`${t("Flip horizontally")} (H)`}
        onclick={() => viewer.toggleFlipX()}
      >
        <Icon name="flip-h" size={16} />
      </button>
      <button
        class="iv-btn"
        class:is-active={viewer.checkerboard}
        type="button"
        {disabled}
        aria-pressed={viewer.checkerboard}
        aria-label={t("Checkerboard")}
        data-tooltip={`${t("Checkerboard")} (B)`}
        onclick={() => {
          viewer.interacted = true;
          viewer.checkerboard = !viewer.checkerboard;
        }}
      >
        <Icon name="grid" size={16} />
      </button>
      {#if viewer.isTransformed}
        <button
          class="iv-btn"
          type="button"
          {disabled}
          aria-label={t("Reset")}
          data-tooltip={`${t("Reset view")} (0)`}
          onclick={() => viewer.resetView(true)}
        >
          <Icon name="refresh" size={15} />
        </button>
      {/if}
    </div>
  </div>
</div>
