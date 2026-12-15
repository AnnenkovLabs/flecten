<script lang="ts">
  import { onMount } from "svelte";
  import { t } from "../../lib/i18n.svelte";
  import {
    createDefaultMascots,
    drawHabitatProp,
    drawMascot,
    MASCOT_H,
    MASCOT_W,
    resolveHabitatKind,
    stepMascots,
    type MascotId,
    type MascotState,
  } from "../../lib/themes/prism-mascots";

  interface Props {
    running: boolean;
    hidden?: boolean;
  }

  let { running, hidden = false }: Props = $props();

  let host = $state<HTMLDivElement | null>(null);
  let canvas = $state<HTMLCanvasElement | null>(null);
  let width = $state(640);
  const HEIGHT = 76;
  const mascots: [MascotState, MascotState] = createDefaultMascots();
  let hitCoords = $state<Record<MascotId, { x: number; bottom: number; stacked: boolean }>>({
    clawd: { x: 0, bottom: HEIGHT - 1, stacked: false },
    octo: { x: 0, bottom: HEIGHT - 1, stacked: false },
  });
  let dragging: { mascot: MascotState; offsetX: number; moved: boolean } | null = null;
  let lastActivityAt = Date.now();
  let tickCount = 0;
  let reducedMotion = $state(false);
  let animating = $state(false);
  let syncLoop = $state<(() => void) | undefined>();

  function pixelX(mascot: MascotState): number {
    const usable = Math.max(MASCOT_W, width - MASCOT_W - 20);
    return 10 + mascot.x * usable;
  }

  function baseYOf(mascot: MascotState): number {
    return mascot.stackedOn ? HEIGHT - MASCOT_H + 5 : HEIGHT - 1;
  }

  function syncHitBoxes(): void {
    const next = { ...hitCoords };
    for (const mascot of mascots) {
      const carrier = mascot.stackedOn ? mascots.find((m) => m.id === mascot.stackedOn) : undefined;
      const x = carrier ? pixelX(carrier) : pixelX(mascot);
      next[mascot.id] = { x, bottom: baseYOf(mascot), stacked: mascot.stackedOn !== null };
    }
    hitCoords = next;
  }

  function render(): void {
    if (!canvas || hidden || !host?.clientWidth || document.hidden) return;
    const ctx = canvas.getContext("2d");
    if (!ctx) return;
    const dpr = Math.min(2, window.devicePixelRatio || 1);
    const targetW = Math.max(1, Math.round(width * dpr));
    const targetH = Math.round(HEIGHT * dpr);
    if (canvas.width !== targetW || canvas.height !== targetH) {
      canvas.width = targetW;
      canvas.height = targetH;
    }
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    ctx.imageSmoothingEnabled = false;
    ctx.clearRect(0, 0, width, HEIGHT);

    // Day/night pixel habitat prop perched calmly on the left rim of the composer.
    drawHabitatProp(ctx, resolveHabitatKind(), tickCount, 18, HEIGHT - 5);

    // Draw grounded companions first so stacked companion sits cleanly on top.
    const order = [...mascots].sort((a, b) => Number(a.stackedOn !== null) - Number(b.stackedOn !== null));
    for (const mascot of order) {
      const carrier = mascot.stackedOn ? mascots.find((m) => m.id === mascot.stackedOn) : undefined;
      const x = carrier ? pixelX(carrier) : pixelX(mascot);
      drawMascot(ctx, mascot, tickCount, x, baseYOf(mascot));
    }
  }

  function pet(mascot: MascotState): void {
    lastActivityAt = Date.now();
    if (mascot.stackedOn) mascot.stackedOn = null;
    mascot.wanderTarget = null;
    mascot.vy = reducedMotion ? 0 : -8.5;
    mascot.jumpY = reducedMotion ? 0 : -1;
    mascot.happyFrames = reducedMotion ? 1 : 14;
    mascot.heartTimer = reducedMotion ? 0 : 12;
    mascot.petCount += 1;
    if (mascot.id === "octo" && mascot.petCount % 3 === 0) {
      mascot.aurora = !mascot.aurora;
    }
    syncHitBoxes();
    render();
  }

  function onMascotPointerDown(mascot: MascotState, event: PointerEvent): void {
    if (!host) return;
    event.preventDefault();
    lastActivityAt = Date.now();
    const rect = host.getBoundingClientRect();
    const carrier = mascot.stackedOn ? mascots.find((m) => m.id === mascot.stackedOn) : undefined;
    const startX = carrier ? pixelX(carrier) : pixelX(mascot);
    mascot.stackedOn = null;
    for (const other of mascots) {
      if (other.stackedOn === mascot.id) other.stackedOn = null;
    }
    dragging = { mascot, offsetX: event.clientX - rect.left - startX, moved: false };
    (event.currentTarget as HTMLElement).setPointerCapture(event.pointerId);
    syncHitBoxes();
  }

  function onMascotPointerMove(event: PointerEvent): void {
    if (!dragging || !host) return;
    const rect = host.getBoundingClientRect();
    const usable = Math.max(1, width - MASCOT_W - 20);
    const rawX = event.clientX - rect.left - dragging.offsetX;
    const clamped = Math.max(0, Math.min(1, (rawX - 10) / usable));
    if (Math.abs(clamped - dragging.mascot.x) > 0.015) dragging.moved = true;
    dragging.mascot.x = clamped;
    syncHitBoxes();
    render();
  }

  function onMascotPointerUp(): void {
    if (!dragging) return;
    const current = dragging;
    dragging = null;
    if (!current.moved) {
      pet(current.mascot);
      return;
    }
    const other = mascots.find((m) => m.id !== current.mascot.id);
    if (other && Math.abs(pixelX(other) - pixelX(current.mascot)) < MASCOT_W * 0.72) {
      current.mascot.stackedOn = other.id as MascotId;
      current.mascot.x = other.x;
      current.mascot.happyFrames = 10;
      current.mascot.heartTimer = 10;
      if (current.mascot.id === "octo") current.mascot.aurora = true;
    }
    syncHitBoxes();
    render();
  }

  $effect(() => {
    if (running) lastActivityAt = Date.now();
  });

  $effect(() => {
    hidden;
    syncLoop?.();
  });

  onMount(() => {
    const el = host;
    if (!el) return;
    const reduced = window.matchMedia("(prefers-reduced-motion: reduce)");
    let timer: ReturnType<typeof setInterval> | undefined;
    const stopLoop = (): void => {
      if (timer !== undefined) clearInterval(timer);
      timer = undefined;
      animating = false;
    };
    const updateLoop = (): void => {
      if (document.hidden || reduced.matches || hidden || !el.clientWidth) {
        stopLoop();
        return;
      }
      if (timer !== undefined) return;
      animating = true;
      timer = setInterval(() => {
        tickCount += 1;
        const idleSeconds = (Date.now() - lastActivityAt) / 1000;
        stepMascots(mascots, { running, idleSeconds, tick: tickCount });
        syncHitBoxes();
        render();
      }, 115);
    };
    syncLoop = updateLoop;
    const updateSize = (): void => {
      updateLoop();
      if (!el.clientWidth) return;
      width = Math.max(160, el.clientWidth);
      syncHitBoxes();
      render();
    };
    const updateMotion = (): void => {
      reducedMotion = reduced.matches;
      if (reducedMotion) for (const mascot of mascots) {
        mascot.jumpY = 0;
        mascot.vy = 0;
        mascot.heartTimer = 0;
        mascot.lookX = 0;
      }
      updateLoop();
      render();
    };
    const observer = new ResizeObserver(updateSize);
    observer.observe(el);
    updateMotion();
    updateSize();

    const onPointerTrack = (event: PointerEvent): void => {
      if (hidden || reducedMotion || !el.clientWidth) return;
      const rect = el.getBoundingClientRect();
      const relX = event.clientX - rect.left;
      for (const mascot of mascots) {
        const mx = pixelX(mascot) + MASCOT_W / 2;
        const dx = relX - mx;
        mascot.lookX = dx < -34 ? -1 : dx > 34 ? 1 : 0;
      }
    };
    const onPointerOut = (): void => {
      for (const mascot of mascots) mascot.lookX = 0;
    };

    window.addEventListener("pointermove", onPointerTrack, { passive: true });
    window.addEventListener("pointerleave", onPointerOut, { passive: true });
    document.addEventListener("visibilitychange", updateSize);
    reduced.addEventListener("change", updateMotion);
    return () => {
      stopLoop();
      observer.disconnect();
      window.removeEventListener("pointermove", onPointerTrack);
      window.removeEventListener("pointerleave", onPointerOut);
      document.removeEventListener("visibilitychange", updateSize);
      reduced.removeEventListener("change", updateMotion);
      syncLoop = undefined;
    };
  });
</script>

<div class="prism-companions" bind:this={host} class:is-hidden={hidden} data-animating={animating} aria-label={t("Pixel companions")}>
  <canvas bind:this={canvas} class="prism-companions-canvas" aria-hidden="true"></canvas>
  {#each mascots as mascot (mascot.id)}
    {@const box = hitCoords[mascot.id]}
    <button
      type="button"
      class="prism-mascot-hit"
      aria-label={mascot.id === "clawd" ? "Clawd" : "Octo"}
      style:left={`${box.x - 4}px`}
      style:top={`${box.bottom - MASCOT_H - 4}px`}
      style:width={`${MASCOT_W + 8}px`}
      style:height={`${MASCOT_H + 8}px`}
      style:z-index={box.stacked ? 2 : 1}
      onpointerdown={(event) => onMascotPointerDown(mascot, event)}
      onpointermove={onMascotPointerMove}
      onpointerup={onMascotPointerUp}
      onpointercancel={onMascotPointerUp}
      onkeydown={(event) => {
        if (event.key === "Enter" || event.key === " ") {
          event.preventDefault();
          pet(mascot);
        }
      }}
    ></button>
  {/each}
</div>

<style>
  .prism-companions {
    position: absolute;
    left: 0;
    right: 0;
    bottom: calc(100% - 7px);
    height: 78px;
    z-index: 3;
    pointer-events: none;
    overflow: visible;
  }

  .prism-companions.is-hidden {
    display: none;
  }

  .prism-companions-canvas {
    display: block;
    width: 100%;
    height: 100%;
    image-rendering: pixelated;
    pointer-events: none;
  }

  .prism-mascot-hit {
    position: absolute;
    padding: 0;
    border: 0;
    border-radius: 8px;
    background: transparent;
    pointer-events: auto;
    cursor: grab;
    touch-action: none;
  }

  .prism-mascot-hit:active {
    cursor: grabbing;
  }

  .prism-mascot-hit:focus-visible {
    outline: 1.5px solid var(--iris);
    outline-offset: 2px;
  }
</style>
