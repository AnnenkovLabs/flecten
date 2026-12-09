<script lang="ts">
  import { t } from "../../lib/i18n.svelte";
  import type { KanbanPriority } from "../../lib/kanban/types";

  interface Props {
    value: KanbanPriority;
    onChange: (next: KanbanPriority) => void;
  }

  let { value, onChange }: Props = $props();

  const LEVELS: readonly { id: KanbanPriority; bars: number }[] = [
    { id: "low", bars: 1 },
    { id: "normal", bars: 2 },
    { id: "high", bars: 3 },
  ];

  const activeIndex = $derived(Math.max(0, LEVELS.findIndex((item) => item.id === value)));
  let track = $state<HTMLDivElement | null>(null);
  let dragging = false;

  function labelFor(id: KanbanPriority): string {
    if (id === "low") return t("Low");
    if (id === "high") return t("High");
    return t("Normal");
  }

  function pickFromClientX(clientX: number): void {
    if (!track) return;
    const rect = track.getBoundingClientRect();
    const ratio = Math.max(0, Math.min(0.999, (clientX - rect.left) / Math.max(1, rect.width)));
    const idx = Math.floor(ratio * LEVELS.length);
    const chosen = LEVELS[idx];
    if (chosen && chosen.id !== value) onChange(chosen.id);
  }

  function onPointerDown(event: PointerEvent): void {
    if (event.button !== 0 || !track) return;
    dragging = true;
    track.setPointerCapture(event.pointerId);
    pickFromClientX(event.clientX);
  }

  function onPointerMove(event: PointerEvent): void {
    if (!dragging) return;
    pickFromClientX(event.clientX);
  }

  function onPointerUp(event: PointerEvent): void {
    if (!dragging) return;
    dragging = false;
    if (track?.hasPointerCapture(event.pointerId)) track.releasePointerCapture(event.pointerId);
  }

  function onKeydown(event: KeyboardEvent): void {
    if (event.key !== "ArrowLeft" && event.key !== "ArrowRight") return;
    event.preventDefault();
    const delta = event.key === "ArrowRight" ? 1 : -1;
    const next = LEVELS[Math.max(0, Math.min(LEVELS.length - 1, activeIndex + delta))];
    if (next) onChange(next.id);
  }
</script>

<div
  class="kb-tumbler"
  data-priority={value}
  style={`--idx: ${activeIndex}`}
  role="radiogroup"
  tabindex="-1"
  aria-label={t("Priority")}
  bind:this={track}
  onpointerdown={onPointerDown}
  onpointermove={onPointerMove}
  onpointerup={onPointerUp}
  onpointercancel={onPointerUp}
>
  <span class="kb-tumbler-thumb" aria-hidden="true"></span>
  {#each LEVELS as level (level.id)}
    {@const active = level.id === value}
    <button
      type="button"
      class="kb-tumbler-stop"
      class:is-active={active}
      role="radio"
      aria-checked={active}
      tabindex={active ? 0 : -1}
      onclick={() => onChange(level.id)}
      onkeydown={onKeydown}
    >
      <span class="kb-bars" aria-hidden="true">
        <i class:is-lit={level.bars >= 1}></i>
        <i class:is-lit={level.bars >= 2}></i>
        <i class:is-lit={level.bars >= 3}></i>
      </span>
      <span>{labelFor(level.id)}</span>
    </button>
  {/each}
</div>
