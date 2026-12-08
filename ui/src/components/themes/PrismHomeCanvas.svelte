<script lang="ts">
  import { onMount } from "svelte";
  import { createPrismFieldRenderer } from "../../lib/themes/prism-field-gl";
  import { createPrismHorizonRenderer } from "../../lib/themes/prism-horizon-gl";

  let stageEl = $state<HTMLDivElement | null>(null);
  let horizonCanvas = $state<HTMLCanvasElement | null>(null);
  let fieldCanvas = $state<HTMLCanvasElement | null>(null);

  onMount(() => {
    const stage = stageEl;
    const hEl = horizonCanvas;
    const fEl = fieldCanvas;
    if (!stage || !hEl || !fEl) return;

    const horizon = createPrismHorizonRenderer(hEl);
    const field = createPrismFieldRenderer(fEl);
    if (!horizon && !field) return;

    const reduced = window.matchMedia("(prefers-reduced-motion: reduce)");
    let dpr = 1;
    let raf = 0;
    let lastTime = performance.now();
    let lastInject = 0;
    let lastPtrX = 0;
    let lastPtrY = 0;
    const startEpoch = performance.now();

    const resize = (): void => {
      const rect = stage.getBoundingClientRect();
      const w = Math.max(1, Math.round(rect.width));
      const h = Math.max(1, Math.round(rect.height));
      dpr = Math.min(2, window.devicePixelRatio || 1);
      const pw = Math.round(w * dpr);
      const ph = Math.round(h * dpr);
      hEl.width = pw;
      hEl.height = ph;
      fEl.width = pw;
      fEl.height = ph;
      field?.resize(w, h, dpr);
      const sec = reduced.matches ? 2.4 : (performance.now() - startEpoch) * 0.001;
      horizon?.draw(sec, dpr);
      field?.stepAndDraw(0, sec, dpr);
    };

    const frame = (now: number): void => {
      raf = 0;
      if (document.hidden || reduced.matches) return;
      const dt = Math.min(0.05, Math.max(0.001, (now - lastTime) * 0.001));
      lastTime = now;
      const sec = (now - startEpoch) * 0.001;
      horizon?.draw(sec, dpr);
      field?.stepAndDraw(dt, sec, dpr);
      raf = requestAnimationFrame(frame);
    };

    const start = (): void => {
      if (!raf && !document.hidden && !reduced.matches) {
        lastTime = performance.now();
        raf = requestAnimationFrame(frame);
      }
    };

    const stop = (): void => {
      if (raf) {
        cancelAnimationFrame(raf);
        raf = 0;
      }
    };

    // Listen on window because .prism-home-stage has pointer-events: none.
    const onMove = (event: PointerEvent): void => {
      const rect = stage.getBoundingClientRect();
      const x = event.clientX - rect.left;
      const y = event.clientY - rect.top;
      const inside = x >= 0 && x <= rect.width && y >= 0 && y <= rect.height;
      field?.setPointer(x, y, inside);
      if (!inside || reduced.matches) return;
      const now = performance.now();
      const dist = Math.hypot(x - lastPtrX, y - lastPtrY);
      if (now - lastInject > 65 && dist > 14) {
        lastInject = now;
        lastPtrX = x;
        lastPtrY = y;
        field?.inject(x, y, 0.45);
      }
    };

    const onDown = (event: PointerEvent): void => {
      if (reduced.matches) return;
      const rect = stage.getBoundingClientRect();
      const x = event.clientX - rect.left;
      const y = event.clientY - rect.top;
      if (x < 0 || x > rect.width || y < 0 || y > rect.height) return;
      field?.inject(x, y, 0.95);
    };

    const onLeave = (): void => {
      field?.setPointer(-9999, -9999, false);
    };

    const onVisibility = (): void => {
      if (document.hidden) stop();
      else start();
    };

    const observer = new ResizeObserver(resize);
    observer.observe(stage);
    window.addEventListener("pointermove", onMove, { passive: true });
    window.addEventListener("pointerdown", onDown, { passive: true });
    window.addEventListener("pointerleave", onLeave, { passive: true });
    document.addEventListener("visibilitychange", onVisibility);

    resize();
    start();

    return () => {
      stop();
      observer.disconnect();
      window.removeEventListener("pointermove", onMove);
      window.removeEventListener("pointerdown", onDown);
      window.removeEventListener("pointerleave", onLeave);
      document.removeEventListener("visibilitychange", onVisibility);
      horizon?.dispose();
      field?.dispose();
    };
  });
</script>

<div class="prism-home-stage" bind:this={stageEl} aria-hidden="true">
  <canvas bind:this={horizonCanvas} class="prism-gl-layer is-horizon"></canvas>
  <canvas bind:this={fieldCanvas} class="prism-gl-layer is-field"></canvas>
</div>

<style>
  .prism-home-stage {
    position: absolute;
    inset: 0;
    z-index: 0;
    pointer-events: none;
    overflow: hidden;
  }

  .prism-gl-layer {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    display: block;
    pointer-events: none;
  }
</style>
