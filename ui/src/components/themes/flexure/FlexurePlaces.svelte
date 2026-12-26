<script module lang="ts">
  import type { PlaceId } from "../../../lib/themes/flexure/places";

  export interface Place {
    id: PlaceId;
    name: string;
    /** Something there waits for the person. */
    count?: number;
    open: () => void;
  }
</script>

<script lang="ts">
  import type { Snippet } from "svelte";
  import { t } from "../../../lib/i18n.svelte";
  import { DEPTH, light, type Palette } from "../../../lib/themes/flexure/light";
  import Icon from "../../Icon.svelte";

  let { places, current, palette, children }: {
    places: Place[];
    current: PlaceId;
    palette: (id: PlaceId) => Palette;
    /** The rest of the header. */
    children: Snippet;
  } = $props();

  const id = $props.id();
  let open = $state(false);
  let mark = $state<HTMLButtonElement>();
  const waiting = $derived(places.reduce((sum, place) => sum + (place.count ?? 0), 0));

  $effect(() => light.tint(palette(current)));
  $effect(() => light.depth(open ? DEPTH.open : DEPTH.closed));

  function go(place: Place): void {
    open = false;
    mark?.focus({ preventScroll: true });
    if (place.id !== current) place.open();
  }

  function onkeydown(event: KeyboardEvent): void {
    if (event.key !== "Escape" || !open) return;
    event.preventDefault();
    event.stopPropagation();
    open = false;
    mark?.focus({ preventScroll: true });
  }
</script>

<canvas class="cloth" aria-hidden="true" {@attach light.header}></canvas>
<header class="head" {onkeydown} role="presentation">
  <button class="mark" type="button" bind:this={mark} aria-expanded={open} aria-controls={id}
    aria-label={waiting ? `${t("Places")}, ${t("Waiting for you")}` : t("Places")}
    data-tooltip={open ? undefined : t("Places")} onclick={() => (open = !open)}>
    <Icon name="mark" size={20} />
    {#if waiting}<span class="dot"></span>{/if}
  </button>
  {@render children()}
</header>
<div class="places" class:open {id} inert={!open} role="group" aria-label={t("Places")} {onkeydown}
  onpointerleave={() => light.tint(palette(current))}>
  <div>
    {#each places as place (place.id)}
      <button type="button" aria-current={place.id === current ? "page" : undefined} data-service={place.id}
        onpointerenter={() => light.tint(palette(place.id))} onfocus={() => light.tint(palette(place.id))}
        onclick={() => go(place)}>
        {place.name}{#if place.count}<span class="count">{place.count}</span>{/if}
      </button>
    {/each}
  </div>
</div>

<style>
  .cloth {
    position: absolute;
    inset: 0 0 auto;
    width: 100%;
    height: 440px;
    pointer-events: none;
  }

  .head {
    position: relative;
    display: flex;
    align-items: center;
    flex: none;
    gap: 2px;
    height: 52px;
    padding: 0 10px 0 14px;
    color: #fff;
    -webkit-app-region: drag;
  }

  .head > :global(button) {
    position: relative;
    display: grid;
    place-items: center;
    flex: none;
    width: 32px;
    height: 32px;
    border-radius: var(--r1);
    color: #fff;
    opacity: 0.92;
    filter: drop-shadow(1px 1px 0 rgba(5, 4, 14, 0.7));
    transition: opacity 150ms, background 150ms;
    -webkit-app-region: no-drag;
  }

  .head > :global(button:hover) {
    opacity: 1;
    background: rgba(255, 255, 255, 0.12);
  }

  .dot {
    position: absolute;
    top: 3px;
    right: 2px;
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: var(--need);
  }

  .places {
    position: relative;
    display: grid;
    flex: none;
    grid-template-rows: 0fr;
    transition: grid-template-rows 500ms var(--ease-soft);
  }

  .places.open {
    grid-template-rows: 1fr;
  }

  .places > div {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    min-height: 0;
    padding: 0 14px;
    overflow: hidden;
  }

  .places button {
    display: flex;
    align-items: baseline;
    gap: 8px;
    min-height: 34px;
    padding: 0 8px;
    border-radius: var(--r1);
    color: #fff;
    font-size: 21px;
    font-weight: 500;
    letter-spacing: -0.02em;
    line-height: 34px;
    opacity: 0.6;
    transition: opacity 150ms, transform 300ms var(--ease-soft);
  }

  .places button:is(:hover, :focus-visible) {
    opacity: 1;
    transform: translateX(5px);
  }

  .places button[aria-current] {
    opacity: 1;
  }

  .count {
    color: var(--need);
    font-size: 14px;
    font-weight: 600;
    letter-spacing: 0;
  }

  @media (prefers-reduced-motion: reduce) {
    .places,
    .places button {
      transition: none;
    }
  }
</style>
