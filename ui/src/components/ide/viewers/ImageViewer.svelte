<script lang="ts">
  import { t } from "../../../lib/i18n.svelte";
  import { formatFileSize, workspaceMediaUrl } from "../../../lib/ide/media-url";
  import "./viewers.css";

  let {
    path,
    size,
    revision,
    mime = "",
  }: {
    path: string;
    size: number;
    revision: number;
    mime?: string;
  } = $props();

  let zoom = $state<number | "fit">("fit");
  let checkerboard = $state(true);
  let naturalWidth = $state(0);
  let naturalHeight = $state(0);
  let loadError = $state(false);
  let panX = $state(0);
  let panY = $state(0);
  let dragging = $state(false);
  let dragOriginX = 0;
  let dragOriginY = 0;

  const src = $derived(workspaceMediaUrl(path, revision));
  const zoomPercent = $derived(zoom === "fit" ? t("Fit") : `${Math.round(zoom * 100)}%`);

  $effect(() => {
    void src;
    loadError = false;
    naturalWidth = 0;
    naturalHeight = 0;
    zoom = "fit";
    panX = 0;
    panY = 0;
  });

  function stepZoom(factor: number): void {
    const current = zoom === "fit" ? 1 : zoom;
    zoom = Math.min(8, Math.max(0.1, Math.round(current * factor * 100) / 100));
  }

  function resetFit(): void {
    zoom = "fit";
    panX = 0;
    panY = 0;
  }

  function setActual(): void {
    zoom = 1;
    panX = 0;
    panY = 0;
  }

  function onWheel(event: WheelEvent): void {
    event.preventDefault();
    stepZoom(event.deltaY < 0 ? 1.15 : 1 / 1.15);
  }

  function onPointerDown(event: PointerEvent): void {
    if (zoom === "fit" || event.button !== 0) return;
    dragging = true;
    dragOriginX = event.clientX - panX;
    dragOriginY = event.clientY - panY;
    (event.currentTarget as HTMLElement).setPointerCapture(event.pointerId);
  }

  function onPointerMove(event: PointerEvent): void {
    if (!dragging) return;
    panX = event.clientX - dragOriginX;
    panY = event.clientY - dragOriginY;
  }

  function onPointerUp(): void {
    dragging = false;
  }
</script>

<div class="viewer-root">
  <div class="viewer-bar">
    <button
      class="viewer-btn"
      type="button"
      aria-label={t("Zoom out")}
      onclick={() => stepZoom(0.8)}
    >
      -
    </button>
    <span class="viewer-meta">{zoomPercent}</span>
    <button
      class="viewer-btn"
      type="button"
      aria-label={t("Zoom in")}
      onclick={() => stepZoom(1.25)}
    >
      +
    </button>
    <button
      class="viewer-btn"
      class:active={zoom === "fit"}
      type="button"
      onclick={resetFit}
    >
      {t("Fit")}
    </button>
    <button
      class="viewer-btn"
      class:active={zoom === 1}
      type="button"
      onclick={setActual}
    >
      100%
    </button>
    <button
      class="viewer-btn"
      type="button"
      aria-pressed={checkerboard}
      onclick={() => (checkerboard = !checkerboard)}
    >
      {t("Checkerboard")}
    </button>
    <span class="viewer-bar-spacer"></span>
    {#if naturalWidth > 0 && naturalHeight > 0}
      <span class="viewer-meta">{naturalWidth} × {naturalHeight}</span>
    {/if}
    {#if mime}
      <span class="viewer-meta">{mime}</span>
    {/if}
    <span class="viewer-meta">{formatFileSize(size)}</span>
  </div>

  {#if loadError}
    <div class="viewer-empty" role="alert">
      <p>{t("Could not render this image.")}</p>
    </div>
  {:else}
    <div
      class="image-stage"
      class:checkerboard
      class:pannable={zoom !== "fit"}
      class:dragging
      role="presentation"
      onwheel={onWheel}
      onpointerdown={onPointerDown}
      onpointermove={onPointerMove}
      onpointerup={onPointerUp}
      onpointercancel={onPointerUp}
    >
      <img
        {src}
        alt={path}
        draggable="false"
        class:free-scale={zoom !== "fit"}
        style={zoom === "fit"
          ? undefined
          : `transform: translate(${panX}px, ${panY}px) scale(${zoom});`}
        onload={(event) => {
          const img = event.currentTarget as HTMLImageElement;
          naturalWidth = img.naturalWidth;
          naturalHeight = img.naturalHeight;
        }}
        onerror={() => {
          loadError = true;
        }}
      />
    </div>
  {/if}
</div>
