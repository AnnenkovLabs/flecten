<script lang="ts">
  import type { FitLayout, MinimapRect, RotationDegrees } from "../../lib/image-viewer/geometry";

  interface Props {
    src: string;
    layout: FitLayout;
    minimap: MinimapRect;
    rotation: RotationDegrees;
    flipX: boolean;
    flipY: boolean;
    onPanToNormalized: (normX: number, normY: number) => void;
  }

  let { src, layout, minimap, rotation, flipX, flipY, onPanToNormalized }: Props = $props();

  let minimapEl = $state<HTMLDivElement | null>(null);
  let dragging = $state(false);

  const boxSize = $derived.by(() => {
    if (!layout.displayWidth || !layout.displayHeight) return { width: 140, height: 96 };
    const ratio = Math.min(148 / layout.displayWidth, 104 / layout.displayHeight);
    return {
      width: Math.max(44, Math.round(layout.displayWidth * ratio)),
      height: Math.max(44, Math.round(layout.displayHeight * ratio)),
    };
  });

  const imgSize = $derived(
    rotation === 90 || rotation === 270
      ? { width: boxSize.height, height: boxSize.width }
      : boxSize,
  );

  function applyPointer(event: PointerEvent): void {
    if (!minimapEl) return;
    const rect = minimapEl.getBoundingClientRect();
    if (rect.width <= 0 || rect.height <= 0) return;
    onPanToNormalized((event.clientX - rect.left) / rect.width, (event.clientY - rect.top) / rect.height);
  }
</script>

<div
  bind:this={minimapEl}
  class="iv-minimap"
  style:width={`${boxSize.width}px`}
  style:height={`${boxSize.height}px`}
  role="presentation"
  onpointerdown={(event) => {
    event.stopPropagation();
    dragging = true;
    minimapEl?.setPointerCapture(event.pointerId);
    applyPointer(event);
  }}
  onpointermove={(event) => {
    if (!dragging) return;
    event.stopPropagation();
    applyPointer(event);
  }}
  onpointerup={(event) => {
    dragging = false;
    if (minimapEl?.hasPointerCapture(event.pointerId)) {
      minimapEl.releasePointerCapture(event.pointerId);
    }
  }}
>
  <img
    {src}
    alt=""
    class="iv-minimap-img"
    draggable="false"
    style:width={`${imgSize.width}px`}
    style:height={`${imgSize.height}px`}
    style:transform={`translate(-50%, -50%) rotate(${rotation}deg) scale(${flipX ? -1 : 1}, ${flipY ? -1 : 1})`}
  />
  <div
    class="iv-minimap-box"
    style:left={`${minimap.x * 100}%`}
    style:top={`${minimap.y * 100}%`}
    style:width={`${minimap.w * 100}%`}
    style:height={`${minimap.h * 100}%`}
  ></div>
</div>
