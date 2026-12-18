<script lang="ts">
  import { onDestroy, onMount } from "svelte";
  import { t } from "../../lib/i18n.svelte";
  import {
    clampPan,
    fitLayout,
    isInsideImage,
    minimapViewport,
    panFromMinimapPoint,
    rotatedSize,
    stagePointToNormalizedImage,
    type Rect,
  } from "../../lib/image-viewer/geometry";
  import {
    downloadFileName,
    loadMessageImage,
    renderTransformedBlob,
  } from "../../lib/image-viewer/media";
  import { handleViewerKeydown } from "../../lib/image-viewer/shortcuts";
  import { ImageViewerState } from "../../lib/image-viewer/state.svelte";
  import type { MessageImage } from "../../lib/message-types";
  import { modal } from "../../lib/modal";
  import { overlayPresence } from "../../lib/overlay-presence";
  import { isModifier } from "../../lib/platform";
  import Icon from "../Icon.svelte";
  import ImageLightboxHeader from "./ImageLightboxHeader.svelte";
  import ImageLoupe from "./ImageLoupe.svelte";
  import ImageMinimap from "./ImageMinimap.svelte";
  import ImageViewerDock from "./ImageViewerDock.svelte";
  import "./image-lightbox.css";

  interface Props {
    images: readonly MessageImage[];
    initialIndex: number;
    sessionId: string;
    onClose: () => void;
  }

  let { images, initialIndex, sessionId, onClose }: Props = $props();

  const viewer = new ImageViewerState();
  let activeIndex = $state(0);
  let loading = $state(true);
  let error = $state("");
  let copied = $state(false);
  let fileSize = $state(0);
  let imageEl = $state<HTMLImageElement | null>(null);
  let imageSrc = $state("");
  let stageEl = $state<HTMLDivElement | null>(null);
  let stageRect = $state<Rect>({ left: 0, top: 0, width: 0, height: 0 });
  let thumbs = $state(new Map<number, string>());
  let panning = $state(false);

  let panStart: { x: number; y: number; originX: number; originY: number } | null = null;
  let suppressBackdropClose = false;
  let copyTimer: ReturnType<typeof setTimeout> | undefined;

  $effect(() => {
    activeIndex = Math.max(0, Math.min(images.length - 1, initialIndex));
  });

  const current = $derived(images[activeIndex] ?? images[0]);
  const naturalDims = $derived(
    imageEl ? rotatedSize(imageEl.naturalWidth, imageEl.naturalHeight, viewer.rotation) : { width: 0, height: 0 },
  );
  const layout = $derived(
    imageEl
      ? fitLayout(imageEl.naturalWidth, imageEl.naturalHeight, stageRect.width, stageRect.height, viewer.rotation)
      : { baseWidth: 0, baseHeight: 0, displayWidth: 0, displayHeight: 0, fitScale: 1, actualZoom: 1 },
  );
  const effectivePercent = $derived(Math.round(layout.fitScale * viewer.zoom * 100));
  const zoomLabel = $derived(Math.abs(viewer.zoom - 1) <= 0.015 ? t("Fit") : `${effectivePercent}%`);
  const isActualSize = $derived(Math.abs(viewer.zoom - layout.actualZoom) <= 0.03);
  const minimap = $derived(
    minimapViewport(layout.displayWidth, layout.displayHeight, viewer.zoom, viewer.pan, stageRect.width, stageRect.height),
  );

  function measureStage(): void {
    if (!stageEl) return;
    const rect = stageEl.getBoundingClientRect();
    stageRect = { left: rect.left, top: rect.top, width: rect.width, height: rect.height };
  }

  $effect(() => {
    const el = stageEl;
    if (!el) return;
    measureStage();
    const observer = new ResizeObserver(() => measureStage());
    observer.observe(el);
    window.addEventListener("resize", measureStage);
    return () => {
      observer.disconnect();
      window.removeEventListener("resize", measureStage);
    };
  });

  $effect(() => {
    const target = current;
    const index = activeIndex;
    if (!target) return;
    let cancelled = false;
    loading = true;
    error = "";
    imageEl = null;
    imageSrc = "";
    viewer.resetView(false);
    viewer.loupeHeld = false;

    void loadMessageImage(target, sessionId)
      .then((loaded) => {
        if (cancelled) return;
        imageEl = loaded.element;
        imageSrc = loaded.src;
        fileSize = loaded.size || target.bytes || 0;
        loading = false;
        const next = new Map(thumbs);
        next.set(index, loaded.src);
        thumbs = next;
      })
      .catch(() => {
        if (cancelled) return;
        error = t("Could not load this image.");
        loading = false;
      });
    return () => {
      cancelled = true;
    };
  });

  $effect(() => {
    if (images.length <= 1) return;
    let cancelled = false;
    for (const [index, img] of images.entries()) {
      if (thumbs.has(index)) continue;
      void loadMessageImage(img, sessionId)
        .then((loaded) => {
          if (cancelled) return;
          const next = new Map(thumbs);
          next.set(index, loaded.src);
          thumbs = next;
        })
        .catch(() => undefined);
    }
    return () => {
      cancelled = true;
    };
  });

  function selectImage(index: number): void {
    if (images.length <= 1) return;
    activeIndex = ((index % images.length) + images.length) % images.length;
  }

  function pointerOnImage(clientX: number, clientY: number): boolean {
    if (!imageEl) return false;
    measureStage();
    const point = stagePointToNormalizedImage(
      clientX,
      clientY,
      stageRect,
      layout,
      viewer.zoom,
      viewer.pan,
      viewer.rotation,
      viewer.flipX,
      viewer.flipY,
    );
    return isInsideImage(point);
  }

  function onStagePointerDown(event: PointerEvent): void {
    if (!imageEl || loading || error || !stageEl) return;
    const target = event.target as HTMLElement | null;
    if (target?.closest(".iv-minimap, .iv-nav-btn")) return;

    if (!pointerOnImage(event.clientX, event.clientY)) {
      if (event.button === 0 && !viewer.loupeLocked) onClose();
      return;
    }

    // Discord ImageZoom ergonomics: hold left button at Fit (or right/Alt at any zoom) for instant loupe.
    const wantsLoupe =
      event.button === 2 ||
      (event.button === 0 && (event.altKey || viewer.loupeLocked || viewer.zoom <= 1.02));
    if (wantsLoupe) {
      event.preventDefault();
      suppressBackdropClose = true;
      viewer.interacted = true;
      viewer.loupeHeld = true;
      viewer.loupeCursor = { x: event.clientX, y: event.clientY };
      try {
        stageEl.setPointerCapture(event.pointerId);
      } catch {
        // Synthetic pointer events may not have an active pointer id to capture.
      }
      return;
    }

    if (event.button === 0 && viewer.zoom > 1.02) {
      event.preventDefault();
      suppressBackdropClose = true;
      viewer.smooth = false;
      panning = true;
      panStart = { x: event.clientX, y: event.clientY, originX: viewer.pan.x, originY: viewer.pan.y };
      try {
        stageEl.setPointerCapture(event.pointerId);
      } catch {
        // Synthetic pointer events may not have an active pointer id to capture.
      }
    }
  }

  function onStagePointerMove(event: PointerEvent): void {
    if (viewer.loupeHeld || viewer.loupeLocked) {
      if (viewer.loupeLocked && !viewer.loupeHeld && !pointerOnImage(event.clientX, event.clientY)) {
        viewer.loupeCursor = null;
        return;
      }
      viewer.loupeCursor = { x: event.clientX, y: event.clientY };
      return;
    }
    if (!panning || !panStart) return;
    viewer.pan = clampPan(
      { x: panStart.originX + (event.clientX - panStart.x), y: panStart.originY + (event.clientY - panStart.y) },
      layout.displayWidth,
      layout.displayHeight,
      viewer.zoom,
      stageRect.width,
      stageRect.height,
    );
  }

  function onStagePointerUp(event: PointerEvent): void {
    if (viewer.loupeHeld) {
      viewer.loupeHeld = false;
      if (!viewer.loupeLocked) viewer.loupeCursor = null;
    }
    if (panning) {
      panning = false;
      panStart = null;
    }
    if (stageEl?.hasPointerCapture(event.pointerId)) stageEl.releasePointerCapture(event.pointerId);
    setTimeout(() => {
      suppressBackdropClose = false;
    }, 0);
  }

  function onStageDoubleClick(event: MouseEvent): void {
    if (!imageEl || loading || error || !pointerOnImage(event.clientX, event.clientY)) return;
    measureStage();
    if (viewer.zoom > 1.05) {
      viewer.resetZoom(true);
    } else {
      const targetZoom = Math.max(2, Math.min(3, layout.actualZoom));
      viewer.setZoomAt(targetZoom, event.clientX, event.clientY, stageRect, layout, true);
    }
  }

  function onStageWheel(event: WheelEvent): void {
    if (!imageEl || loading || error) return;
    event.preventDefault();
    measureStage();
    if (viewer.loupeActive) {
      if (event.shiftKey) viewer.stepLoupeSize(event.deltaY < 0 ? 22 : -22);
      else viewer.stepLoupeZoom(event.deltaY < 0 ? 1.15 : 1 / 1.15);
      return;
    }
    const factor = event.deltaY < 0 ? 1.16 : 1 / 1.16;
    viewer.setZoomAt(viewer.zoom * factor, event.clientX, event.clientY, stageRect, layout, false);
  }

  async function copyCurrentImage(): Promise<void> {
    if (!imageEl || typeof ClipboardItem === "undefined") return;
    try {
      const blob = await renderTransformedBlob(imageEl, viewer.rotation, viewer.flipX, viewer.flipY);
      await navigator.clipboard.write([new ClipboardItem({ "image/png": blob })]);
      copied = true;
      clearTimeout(copyTimer);
      copyTimer = setTimeout(() => (copied = false), 1500);
    } catch {
      error = t("Could not copy image to clipboard.");
    }
  }

  async function downloadCurrentImage(): Promise<void> {
    if (!imageEl || !current) return;
    try {
      const blob = await renderTransformedBlob(imageEl, viewer.rotation, viewer.flipX, viewer.flipY);
      const url = URL.createObjectURL(blob);
      const link = document.createElement("a");
      link.href = url;
      link.download = downloadFileName(current);
      link.click();
      setTimeout(() => URL.revokeObjectURL(url), 1000);
    } catch {
      error = t("Could not save image.");
    }
  }

  onMount(() => {
    const onKeydown = (event: KeyboardEvent) =>
      handleViewerKeydown(event, {
        viewer,
        stageRect,
        layout,
        loading,
        hasError: Boolean(error),
        imageCount: images.length,
        isModifier,
        onStepImage: (delta) => selectImage(activeIndex + delta),
        onCopy: () => void copyCurrentImage(),
        onDownload: () => void downloadCurrentImage(),
        onClose,
      });
    window.addEventListener("keydown", onKeydown, true);
    return () => window.removeEventListener("keydown", onKeydown, true);
  });

  onDestroy(() => {
    clearTimeout(copyTimer);
    viewer.dispose();
  });
</script>

<dialog
  class="iv-modal"
  use:modal
  transition:overlayPresence|global
  aria-label={current?.label ?? t("Image")}
  oncancel={(event) => {
    event.preventDefault();
    onClose();
  }}
  onclick={(event) => {
    if (event.target === event.currentTarget && !suppressBackdropClose) onClose();
  }}
>
  <ImageLightboxHeader
    {current}
    width={naturalDims.width}
    height={naturalDims.height}
    {fileSize}
    {activeIndex}
    total={images.length}
    disabled={loading || Boolean(error)}
    {copied}
    onCopy={() => void copyCurrentImage()}
    onDownload={() => void downloadCurrentImage()}
    {onClose}
  />

  <div
    bind:this={stageEl}
    class="iv-stage"
    class:is-loupe-active={viewer.loupeActive}
    class:is-loupe-ready={!loading && !error && (viewer.zoom <= 1.02 || viewer.loupeLocked)}
    class:is-pannable={!loading && !error && viewer.zoom > 1.02 && !viewer.loupeLocked}
    class:is-panning={panning}
    role="presentation"
    onpointerdown={onStagePointerDown}
    onpointermove={onStagePointerMove}
    onpointerup={onStagePointerUp}
    onpointercancel={onStagePointerUp}
    onpointerleave={() => {
      if (!viewer.loupeHeld) viewer.loupeCursor = null;
    }}
    ondblclick={onStageDoubleClick}
    onwheel={onStageWheel}
    oncontextmenu={(event) => {
      if (pointerOnImage(event.clientX, event.clientY)) event.preventDefault();
    }}
  >
    {#if loading}
      <p class="iv-state" role="status">{t("Loading image…")}</p>
    {:else if error}
      <p class="iv-state is-error" role="alert">{error}</p>
    {:else if imageEl && imageSrc}
      <div
        class="iv-image-frame"
        class:is-smooth={viewer.smooth}
        class:is-checkerboard={viewer.checkerboard}
        style:width={`${layout.baseWidth}px`}
        style:height={`${layout.baseHeight}px`}
        style:transform={`translate3d(${viewer.pan.x}px, ${viewer.pan.y}px, 0) scale(${viewer.zoom}) rotate(${viewer.rotation}deg) scale(${viewer.flipX ? -1 : 1}, ${viewer.flipY ? -1 : 1})`}
      >
        <img
          src={imageSrc}
          alt={current?.label ?? ""}
          class="iv-image"
          class:is-crisp={viewer.crispPixels}
          draggable="false"
        />
      </div>

      {#if viewer.loupeActive && viewer.loupeCursor}
        <ImageLoupe
          image={imageEl}
          cursor={viewer.loupeCursor}
          {stageRect}
          {layout}
          zoom={viewer.zoom}
          pan={viewer.pan}
          rotation={viewer.rotation}
          flipX={viewer.flipX}
          flipY={viewer.flipY}
          loupeZoom={viewer.loupeZoom}
          loupeSize={viewer.loupeSize}
          shape={viewer.loupeShape}
          checkerboard={viewer.checkerboard}
          crispPixels={viewer.crispPixels}
          showSize={viewer.loupeResizing}
        />
      {/if}

      {#if minimap.overflows}
        <ImageMinimap
          src={imageSrc}
          {layout}
          {minimap}
          rotation={viewer.rotation}
          flipX={viewer.flipX}
          flipY={viewer.flipY}
          onPanToNormalized={(nx, ny) => {
            viewer.smooth = false;
            viewer.pan = panFromMinimapPoint(
              nx,
              ny,
              layout.displayWidth,
              layout.displayHeight,
              viewer.zoom,
              stageRect.width,
              stageRect.height,
            );
          }}
        />
      {/if}
    {/if}

    {#if images.length > 1}
      <button
        class="iv-nav-btn is-prev"
        type="button"
        aria-label={t("Previous image")}
        onclick={() => selectImage(activeIndex - 1)}
      >
        <span class="iv-nav-flip"><Icon name="chevron-right" size={18} /></span>
      </button>
      <button
        class="iv-nav-btn is-next"
        type="button"
        aria-label={t("Next image")}
        onclick={() => selectImage(activeIndex + 1)}
      >
        <Icon name="chevron-right" size={18} />
      </button>
    {/if}

    {#if !loading && !error && !viewer.interacted}
      <div class="iv-hint" aria-hidden="true">
        {t("Hold on image for loupe · Scroll to zoom · Double-click 2×")}
      </div>
    {/if}
  </div>

  <ImageViewerDock
    {viewer}
    {zoomLabel}
    {isActualSize}
    disabled={loading || Boolean(error)}
    {images}
    {activeIndex}
    {thumbs}
    onZoomOut={() => viewer.setZoomCentered(viewer.zoom / 1.25, stageRect, layout, true)}
    onZoomIn={() => viewer.setZoomCentered(viewer.zoom * 1.25, stageRect, layout, true)}
    onResetZoom={() => viewer.resetZoom(true)}
    onActualSize={() => viewer.setActualSize(stageRect, layout)}
    onSelectImage={selectImage}
  />
</dialog>
