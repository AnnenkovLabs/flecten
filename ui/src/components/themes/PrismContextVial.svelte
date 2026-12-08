<script lang="ts">
  import { onMount } from "svelte";
  import { type ContextLevel, shortTokens } from "../../lib/context-meter.svelte";
  import { t } from "../../lib/i18n.svelte";

  interface Props {
    percent: number;
    windowTokens: number;
    level: ContextLevel;
    running: boolean;
  }

  let { percent, windowTokens, level, running }: Props = $props();
  let canvas = $state<HTMLCanvasElement | null>(null);

  const W = 98;
  const H = 176;
  const TUBE_X = 12;
  const TUBE_Y = 12;
  const TUBE_W = 36;
  const TUBE_H = 152;
  const TUBE_R = 18;
  const NODES = 18;

  let heights = new Float32Array(NODES);
  let velocities = new Float32Array(NODES);
  let wakeRef: (() => void) | null = null;

  const ticks = $derived(
    windowTokens > 0
      ? [
          { pct: 75, label: shortTokens(Math.round(windowTokens * 0.75)) },
          { pct: 50, label: shortTokens(Math.round(windowTokens * 0.5)) },
          { pct: 25, label: shortTokens(Math.round(windowTokens * 0.25)) },
        ]
      : [
          { pct: 75, label: "75%" },
          { pct: 50, label: "50%" },
          { pct: 25, label: "25%" },
        ],
  );

  function slosh(impulse = 4.2): void {
    const mid = Math.floor(NODES * 0.5);
    velocities[mid] = (velocities[mid] ?? 0) + impulse;
    velocities[mid - 1] = (velocities[mid - 1] ?? 0) + impulse * 0.6;
    velocities[mid + 1] = (velocities[mid + 1] ?? 0) - impulse * 0.7;
    wakeRef?.();
  }

  onMount(() => {
    const cv = canvas;
    if (!cv) return;
    const ctx = cv.getContext("2d");
    if (!ctx) return;

    const dpr = Math.min(2, window.devicePixelRatio || 1);
    cv.width = W * dpr;
    cv.height = H * dpr;
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);

    const reduced = window.matchMedia("(prefers-reduced-motion: reduce)");
    const bubbles = Array.from({ length: 12 }, (_, i) => ({
      x: 0.16 + ((i * 37) % 68) / 100,
      y: ((i * 53) % 100) / 100,
      r: 0.8 + (i % 3) * 0.55,
      speed: 0.14 + (i % 4) * 0.05,
    }));

    let raf = 0;
    let displayFill = Math.max(0.06, Math.min(0.96, percent / 100));
    let lastTime = performance.now();

    function tubePath(inset = 0): void {
      if (!ctx) return;
      const x = TUBE_X + inset;
      const y = TUBE_Y + inset;
      const w = TUBE_W - inset * 2;
      const h = TUBE_H - inset * 2;
      const r = Math.max(4, TUBE_R - inset);
      ctx.beginPath();
      ctx.moveTo(x + r, y);
      ctx.arcTo(x + w, y, x + w, y + h, r);
      ctx.arcTo(x + w, y + h, x, y + h, r);
      ctx.arcTo(x, y + h, x, y, r);
      ctx.arcTo(x, y, x + w, y, r);
      ctx.closePath();
    }

    function colorsFor(): { top: string; mid: string; deep: string; glow: string } {
      if (level === "high" || level === "critical") {
        return { top: "#ff9b96", mid: "#ea6460", deep: "#7e1f24", glow: "rgba(234, 100, 96, 0.55)" };
      }
      if (level === "warn") {
        return { top: "#fde08d", mid: "#f0b84b", deep: "#7c4b11", glow: "rgba(240, 184, 75, 0.52)" };
      }
      return { top: "#8ce0ff", mid: "#3b82f6", deep: "#132c68", glow: "rgba(92, 198, 252, 0.58)" };
    }

    function draw(now: number): void {
      raf = 0;
      if (!ctx) return;
      const dt = Math.min(0.05, (now - lastTime) / 1000);
      lastTime = now;

      const targetFill = Math.max(0.05, Math.min(0.96, percent / 100));
      displayFill += (targetFill - displayFill) * Math.min(1, dt * 8);

      // 1D damped shallow-water spring integration.
      let energy = Math.abs(targetFill - displayFill);
      if (!reduced.matches) {
        for (let i = 0; i < NODES; i += 1) {
          const h = heights[i] ?? 0;
          const v = velocities[i] ?? 0;
          const nextV = (v - h * 0.045) * 0.94;
          velocities[i] = nextV;
          heights[i] = h + nextV;
          energy += Math.abs(h) + Math.abs(nextV);
        }
        for (let pass = 0; pass < 2; pass += 1) {
          for (let i = 0; i < NODES; i += 1) {
            const cur = heights[i] ?? 0;
            if (i > 0) velocities[i - 1] = (velocities[i - 1] ?? 0) + 0.14 * (cur - (heights[i - 1] ?? 0));
            if (i < NODES - 1) velocities[i + 1] = (velocities[i + 1] ?? 0) + 0.14 * (cur - (heights[i + 1] ?? 0));
          }
        }
      }

      ctx.clearRect(0, 0, W, H);

      // Smoked glass well background.
      ctx.save();
      tubePath(0);
      const wellGrad = ctx.createLinearGradient(TUBE_X, TUBE_Y, TUBE_X + TUBE_W, TUBE_Y);
      wellGrad.addColorStop(0, "rgba(18, 22, 34, 0.92)");
      wellGrad.addColorStop(0.5, "rgba(9, 11, 18, 0.95)");
      wellGrad.addColorStop(1, "rgba(22, 27, 42, 0.88)");
      ctx.fillStyle = wellGrad;
      ctx.fill();
      ctx.clip();

      // Liquid body with live wave surface.
      const palette = colorsFor();
      const surfaceBase = TUBE_Y + TUBE_H - displayFill * (TUBE_H - 12);
      const liqGrad = ctx.createLinearGradient(0, surfaceBase, 0, TUBE_Y + TUBE_H);
      liqGrad.addColorStop(0, palette.top);
      liqGrad.addColorStop(0.18, palette.mid);
      liqGrad.addColorStop(1, palette.deep);

      ctx.beginPath();
      ctx.moveTo(TUBE_X, TUBE_Y + TUBE_H);
      for (let i = 0; i < NODES; i += 1) {
        const px = TUBE_X + (i / (NODES - 1)) * TUBE_W;
        const idleWave = running && !reduced.matches ? Math.sin(now * 0.005 + i * 0.65) * 1.4 : 0;
        const py = surfaceBase + (heights[i] ?? 0) + idleWave;
        ctx.lineTo(px, py);
      }
      ctx.lineTo(TUBE_X + TUBE_W, TUBE_Y + TUBE_H);
      ctx.closePath();
      ctx.fillStyle = liqGrad;
      ctx.fill();

      // Surface luminous meniscus rim.
      ctx.beginPath();
      for (let i = 0; i < NODES; i += 1) {
        const px = TUBE_X + (i / (NODES - 1)) * TUBE_W;
        const idleWave = running && !reduced.matches ? Math.sin(now * 0.005 + i * 0.65) * 1.4 : 0;
        const py = surfaceBase + (heights[i] ?? 0) + idleWave;
        if (i === 0) ctx.moveTo(px, py);
        else ctx.lineTo(px, py);
      }
      ctx.strokeStyle = "rgba(235, 248, 255, 0.82)";
      ctx.lineWidth = 1.5;
      ctx.stroke();

      // Rising micro-bubbles inside liquid.
      for (const b of bubbles) {
        if (running && !reduced.matches) {
          b.y -= b.speed * dt;
          if (b.y < 0) b.y = 1;
        }
        const bx = TUBE_X + 4 + b.x * (TUBE_W - 8);
        const by = surfaceBase + 6 + b.y * Math.max(4, TUBE_Y + TUBE_H - surfaceBase - 12);
        if (by > surfaceBase + 4 && by < TUBE_Y + TUBE_H - 4) {
          ctx.fillStyle = "rgba(235, 248, 255, 0.36)";
          ctx.beginPath();
          ctx.arc(bx, by, b.r, 0, Math.PI * 2);
          ctx.fill();
        }
      }

      // Vertical glass specular highlight.
      const sheen = ctx.createLinearGradient(TUBE_X + 4, 0, TUBE_X + 12, 0);
      sheen.addColorStop(0, "rgba(255, 255, 255, 0.24)");
      sheen.addColorStop(1, "rgba(255, 255, 255, 0)");
      ctx.fillStyle = sheen;
      ctx.fillRect(TUBE_X + 4, TUBE_Y + 8, 7, TUBE_H - 16);
      ctx.restore();

      // Crisp outer glass bezel.
      tubePath(0.5);
      ctx.strokeStyle = "rgba(218, 228, 255, 0.26)";
      ctx.lineWidth = 1;
      ctx.stroke();

      // Right-hand graduated scale ticks.
      ctx.font = '500 9.5px ui-monospace, "SF Mono", monospace';
      ctx.fillStyle = "rgba(182, 192, 218, 0.68)";
      ctx.textAlign = "left";
      ctx.textBaseline = "middle";
      for (const tick of ticks) {
        const ty = TUBE_Y + TUBE_H - (tick.pct / 100) * (TUBE_H - 12);
        ctx.fillRect(TUBE_X + TUBE_W + 4, ty - 0.5, 4, 1);
        ctx.fillText(tick.label, TUBE_X + TUBE_W + 10, ty);
      }

      if (!document.hidden && !reduced.matches && (running || energy > 0.04)) {
        raf = requestAnimationFrame(draw);
      }
    }

    const wake = (): void => {
      if (raf) return;
      lastTime = performance.now();
      raf = requestAnimationFrame(draw);
    };
    wakeRef = wake;

    slosh(3.8);
    draw(performance.now());
    return () => {
      if (raf) cancelAnimationFrame(raf);
      wakeRef = null;
    };
  });

  $effect(() => {
    void percent;
    void level;
    void running;
    wakeRef?.();
  });
</script>

<div class="prism-vial">
  <button
    class="prism-vial-btn"
    type="button"
    aria-label={t("Context vial")}
    onclick={() => slosh(5.2)}
    onpointerenter={() => slosh(2.6)}
  >
    <canvas bind:this={canvas} width={W} height={H} aria-hidden="true"></canvas>
  </button>
  <span class="prism-vial-state" class:is-live={running}>
    {Math.round(percent)}%
  </span>
</div>

<style>
  .prism-vial {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding: 6px 8px 4px 2px;
    border-right: 1px solid var(--line);
  }

  .prism-vial-btn {
    display: block;
    padding: 0;
    border-radius: 10px;
    cursor: pointer;
  }

  .prism-vial-btn canvas {
    display: block;
    width: 98px;
    height: 176px;
  }

  .prism-vial-state {
    color: var(--text-2);
    font-size: 11.5px;
    font-weight: 600;
    font-variant-numeric: tabular-nums;
  }

  .prism-vial-state.is-live {
    color: var(--primary-hover);
  }
</style>
