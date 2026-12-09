<script lang="ts">
  import { t } from "../../lib/i18n.svelte";

  export interface MetroStation {
    value: string;
    label: string;
    tooltip?: string;
  }

  interface Props {
    stations: MetroStation[];
    value: string;
    label?: string;
    onChange: (next: string) => void;
  }

  let { stations, value, label, onChange }: Props = $props();

  const activeIndex = $derived.by(() => {
    const idx = stations.findIndex((s) => s.value === value);
    return idx >= 0 ? idx : 0;
  });
  const progress = $derived(stations.length > 1 ? activeIndex / (stations.length - 1) : 0);

  let rail = $state<HTMLDivElement | null>(null);
  let dragging = false;

  function pickAt(clientX: number): void {
    if (!rail || stations.length === 0) return;
    const rect = rail.getBoundingClientRect();
    if (stations.length === 1) {
      const only = stations[0];
      if (only) onChange(only.value);
      return;
    }
    const stepW = rect.width / stations.length;
    const raw = (clientX - rect.left - stepW / 2) / Math.max(1, rect.width - stepW);
    const idx = Math.round(Math.max(0, Math.min(1, raw)) * (stations.length - 1));
    const chosen = stations[idx];
    if (chosen && chosen.value !== value) onChange(chosen.value);
  }

  function onPointerDown(event: PointerEvent): void {
    if (event.button !== 0 || !rail) return;
    dragging = true;
    rail.setPointerCapture(event.pointerId);
    pickAt(event.clientX);
  }

  function onPointerMove(event: PointerEvent): void {
    if (!dragging) return;
    pickAt(event.clientX);
  }

  function onPointerUp(event: PointerEvent): void {
    if (!dragging) return;
    dragging = false;
    if (rail?.hasPointerCapture(event.pointerId)) rail.releasePointerCapture(event.pointerId);
  }

  function onKeydown(event: KeyboardEvent): void {
    if (event.key !== "ArrowLeft" && event.key !== "ArrowRight") return;
    event.preventDefault();
    const delta = event.key === "ArrowRight" ? 1 : -1;
    const next = stations[Math.max(0, Math.min(stations.length - 1, activeIndex + delta))];
    if (next) onChange(next.value);
  }
</script>

<div class="kb-metro">
  <div
    class="kb-metro-line"
    style={`--stops: ${Math.max(1, stations.length)}; --progress: ${progress}`}
    role="radiogroup"
    tabindex="-1"
    aria-label={label ?? t("Target project")}
    bind:this={rail}
    onpointerdown={onPointerDown}
    onpointermove={onPointerMove}
    onpointerup={onPointerUp}
    onpointercancel={onPointerUp}
  >
    {#if stations.length > 1}
      <span class="kb-metro-rail" aria-hidden="true"></span>
      <span class="kb-metro-fill" aria-hidden="true"></span>
    {/if}

    {#each stations as station, idx (station.value)}
      {@const active = idx === activeIndex}
      {@const passed = idx < activeIndex}
      <button
        type="button"
        class="kb-metro-stop"
        class:is-active={active}
        class:is-passed={passed}
        role="radio"
        aria-checked={active}
        tabindex={active ? 0 : -1}
        data-tooltip={station.tooltip ?? station.label}
        onclick={() => onChange(station.value)}
        onkeydown={onKeydown}
      >
        <span class="kb-metro-node" aria-hidden="true">
          <span class="kb-metro-dot"></span>
        </span>
        <span class="kb-metro-name">{station.label}</span>
      </button>
    {/each}
  </div>
</div>
