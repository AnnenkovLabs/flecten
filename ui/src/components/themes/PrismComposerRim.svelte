<script lang="ts">
  import { onMount } from "svelte";

  interface Props {
    running: boolean;
  }

  let { running }: Props = $props();
  let canvas = $state<HTMLCanvasElement | null>(null);
  let wakeRef: (() => void) | null = null;

  onMount(() => {
    const cv = canvas;
    if (!cv) return;
    const ctx = cv.getContext("2d");
    if (!ctx) return;

    const reduced = window.matchMedia("(prefers-reduced-motion: reduce)");
    let width = 0;
    let height = 0;
    let pointerX = -9999;
    let pointerY = -9999;
    let smoothX = 0;
    let smoothY = 0;
    let strength = 0;
    let raf = 0;
    let phase = 0;
    let lastTick = performance.now();

    function syncSize(rect = cv?.getBoundingClientRect()): boolean {
      if (!cv || !rect || rect.width < 2 || rect.height < 2) {
        width = 0;
        height = 0;
        return false;
      }
      width = rect.width;
      height = rect.height;
      const dpr = Math.min(2, window.devicePixelRatio || 1);
      const tw = Math.round(width * dpr);
      const th = Math.round(height * dpr);
      if (cv.width !== tw || cv.height !== th) {
        cv.width = tw;
        cv.height = th;
      }
      ctx?.setTransform(dpr, 0, 0, dpr, 0, 0);
      return true;
    }

    function roundedRectPath(x: number, y: number, w: number, h: number, r: number): boolean {
      if (!ctx || w <= 0 || h <= 0) return false;
      const rr = Math.max(0, Math.min(r, w / 2, h / 2));
      ctx.beginPath();
      ctx.moveTo(x + rr, y);
      ctx.arcTo(x + w, y, x + w, y + h, rr);
      ctx.arcTo(x + w, y + h, x, y + h, rr);
      ctx.arcTo(x, y + h, x, y, rr);
      ctx.arcTo(x, y, x + w, y, rr);
      ctx.closePath();
      return true;
    }

    function drawFrame(now: number): void {
      raf = 0;
      if (!cv || !ctx || document.hidden || reduced.matches) return;
      const dt = Math.min(0.05, (now - lastTick) / 1000);
      lastTick = now;

      const rect = cv.getBoundingClientRect();
      if (rect.width < 2 || rect.height < 2) {
        width = 0;
        height = 0;
        return;
      }
      if (Math.abs(rect.width - width) > 0.5 || Math.abs(rect.height - height) > 0.5) {
        if (!syncSize(rect)) return;
      }

      const lx = pointerX - rect.left;
      const ly = pointerY - rect.top;
      const dx = lx < 0 ? -lx : lx > width ? lx - width : 0;
      const dy = ly < 0 ? -ly : ly > height ? ly - height : 0;
      const dist = Math.hypot(dx, dy);
      const near = pointerX > -5000 && dist < 170;
      const targetStrength = running ? Math.max(0.55, near ? 1 - dist / 170 : 0.55) : near ? 1 - dist / 170 : 0;

      strength += (targetStrength - strength) * Math.min(1, dt * 10);
      if (near) {
        smoothX += (Math.max(0, Math.min(width, lx)) - smoothX) * Math.min(1, dt * 14);
        smoothY += (Math.max(0, Math.min(height, ly)) - smoothY) * Math.min(1, dt * 14);
      } else if (running) {
        phase += dt * 0.55;
        smoothX = width * (0.5 + 0.38 * Math.sin(phase));
        smoothY = 1;
      }

      ctx.clearRect(0, 0, width, height);
      if (strength > 0.015) {
        const radius = Math.max(150, Math.min(260, width * 0.34));
        const grad = ctx.createRadialGradient(smoothX, smoothY, 0, smoothX, smoothY, radius);
        grad.addColorStop(0, `rgba(255, 255, 255, ${(0.88 * strength).toFixed(3)})`);
        grad.addColorStop(0.24, `rgba(66, 133, 244, ${(0.82 * strength).toFixed(3)})`);
        grad.addColorStop(0.52, `rgba(155, 114, 203, ${(0.68 * strength).toFixed(3)})`);
        grad.addColorStop(0.76, `rgba(234, 67, 53, ${(0.45 * strength).toFixed(3)})`);
        grad.addColorStop(0.92, `rgba(251, 188, 4, ${(0.28 * strength).toFixed(3)})`);
        grad.addColorStop(1, "rgba(251, 188, 4, 0)");

        ctx.save();
        if (roundedRectPath(0.75, 0.75, width - 1.5, height - 1.5, 20)) {
          ctx.strokeStyle = grad;
          ctx.lineWidth = 1.5;
          ctx.stroke();
        }
        ctx.restore();
      }

      if (running || near || strength > 0.015) {
        raf = requestAnimationFrame(drawFrame);
      }
    }

    function wake(): void {
      if (raf || document.hidden || reduced.matches) return;
      if (width < 2 || height < 2) {
        if (!syncSize()) return;
      }
      lastTick = performance.now();
      raf = requestAnimationFrame(drawFrame);
    }
    wakeRef = wake;

    const onPointerMove = (event: PointerEvent): void => {
      if (!Number.isFinite(event.clientX) || !Number.isFinite(event.clientY)) return;
      pointerX = event.clientX;
      pointerY = event.clientY;
      wake();
    };
    const onPointerLeave = (): void => {
      pointerX = -9999;
      pointerY = -9999;
      wake();
    };
    const onVisibility = (): void => {
      if (document.hidden && raf) {
        cancelAnimationFrame(raf);
        raf = 0;
      } else if (!document.hidden && running) {
        wake();
      }
    };

    const observer = new ResizeObserver(() => {
      if (syncSize() && (running || strength > 0.015)) wake();
    });
    observer.observe(cv);
    syncSize();
    window.addEventListener("pointermove", onPointerMove, { passive: true });
    window.addEventListener("pointerleave", onPointerLeave, { passive: true });
    document.addEventListener("visibilitychange", onVisibility);
    if (running) wake();

    return () => {
      wakeRef = null;
      if (raf) cancelAnimationFrame(raf);
      observer.disconnect();
      window.removeEventListener("pointermove", onPointerMove);
      window.removeEventListener("pointerleave", onPointerLeave);
      document.removeEventListener("visibilitychange", onVisibility);
    };
  });

  $effect(() => {
    if (running) wakeRef?.();
  });
</script>

<canvas class="prism-composer-rim" bind:this={canvas} aria-hidden="true"></canvas>

<style>
  .prism-composer-rim {
    position: absolute;
    inset: -1px;
    width: calc(100% + 2px);
    height: calc(100% + 2px);
    border-radius: calc(var(--composer-radius, 20px) + 1px);
    pointer-events: none;
    z-index: 4;
  }
</style>
