<script lang="ts">
  import {
    type FitLayout,
    type Point,
    type Rect,
    type RotationDegrees,
    stagePointToNormalizedImage,
  } from "../../lib/image-viewer/geometry";
  import type { LoupeShape } from "../../lib/image-viewer/state.svelte";

  interface Props {
    image: HTMLImageElement;
    cursor: Point;
    stageRect: Rect;
    layout: FitLayout;
    zoom: number;
    pan: Point;
    rotation: RotationDegrees;
    flipX: boolean;
    flipY: boolean;
    loupeZoom: number;
    loupeSize: number;
    shape: LoupeShape;
    checkerboard: boolean;
    crispPixels: boolean;
    showSize: boolean;
  }

  let {
    image,
    cursor,
    stageRect,
    layout,
    zoom,
    pan,
    rotation,
    flipX,
    flipY,
    loupeZoom,
    loupeSize,
    shape,
    checkerboard,
    crispPixels,
    showSize,
  }: Props = $props();

  let canvasEl = $state<HTMLCanvasElement | null>(null);

  const localX = $derived(cursor.x - stageRect.left);
  const localY = $derived(cursor.y - stageRect.top);
  const left = $derived(localX - loupeSize / 2);
  const top = $derived(localY - loupeSize / 2);
  const badgeOnTop = $derived(top + loupeSize + 28 > stageRect.height);
  const showCrosshair = $derived(crispPixels || loupeZoom >= 4);
  const zoomLabel = $derived(
    Number.isInteger(loupeZoom) ? `${loupeZoom}×` : `${loupeZoom.toFixed(1)}×`,
  );

  function drawCheckerboard(ctx: CanvasRenderingContext2D, size: number): void {
    const cell = 10;
    ctx.fillStyle = "#1a1a1f";
    ctx.fillRect(0, 0, size, size);
    ctx.fillStyle = "#26262d";
    for (let y = 0; y < size; y += cell) {
      for (let x = ((y / cell) % 2) * cell; x < size; x += cell * 2) {
        ctx.fillRect(x, y, cell, cell);
      }
    }
  }

  $effect(() => {
    const canvas = canvasEl;
    if (!canvas || !image.naturalWidth || !image.naturalHeight) return;
    const norm = stagePointToNormalizedImage(
      cursor.x,
      cursor.y,
      stageRect,
      layout,
      zoom,
      pan,
      rotation,
      flipX,
      flipY,
    );
    if (!norm) return;

    const dpr = Math.min(window.devicePixelRatio || 1, 3);
    const backing = Math.max(1, Math.round(loupeSize * dpr));
    if (canvas.width !== backing || canvas.height !== backing) {
      canvas.width = backing;
      canvas.height = backing;
    }

    const ctx = canvas.getContext("2d");
    if (!ctx) return;

    ctx.save();
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    if (checkerboard) {
      drawCheckerboard(ctx, loupeSize);
    } else {
      ctx.fillStyle = "#0e0e11";
      ctx.fillRect(0, 0, loupeSize, loupeSize);
    }

    const totalScale = layout.fitScale * zoom * loupeZoom;
    ctx.imageSmoothingEnabled = !crispPixels;
    if (!crispPixels) ctx.imageSmoothingQuality = "high";

    ctx.translate(loupeSize / 2, loupeSize / 2);
    ctx.scale(totalScale, totalScale);
    ctx.rotate((rotation * Math.PI) / 180);
    ctx.scale(flipX ? -1 : 1, flipY ? -1 : 1);
    ctx.drawImage(
      image,
      -norm.x * image.naturalWidth,
      -norm.y * image.naturalHeight,
      image.naturalWidth,
      image.naturalHeight,
    );
    ctx.restore();
  });
</script>

<div
  class="iv-loupe"
  class:is-square={shape === "square"}
  style:width={`${loupeSize}px`}
  style:height={`${loupeSize}px`}
  style:transform={`translate3d(${left}px, ${top}px, 0)`}
  aria-hidden="true"
>
  <canvas bind:this={canvasEl} class="iv-loupe-canvas"></canvas>
  {#if showCrosshair}
    <span class="iv-loupe-crosshair"></span>
  {/if}
  <span class="iv-loupe-badge" class:is-top={badgeOnTop}>
    <span>{zoomLabel}</span>
    {#if showSize}
      <span class="iv-loupe-sep">·</span>
      <span>{loupeSize}px</span>
    {/if}
  </span>
</div>
