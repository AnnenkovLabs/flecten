<script lang="ts">
  import { onMount } from "svelte";
  import { findEmoji, typedEmoji } from "../../lib/atlas/emoji";
  import { t } from "../../lib/i18n.svelte";
  import FloatingMenu from "../FloatingMenu.svelte";

  let {anchor, current, choose, onClose}: {
    anchor: HTMLElement; current: string; choose: (icon: string) => void; onClose: () => void;
  } = $props();
  let query = $state("");
  let input: HTMLInputElement;
  const typed = $derived(typedEmoji(query));
  const shown = $derived(findEmoji(typed ? "" : query));
  function pick(icon: string) { choose(icon); onClose(); }
  function keydown(event: KeyboardEvent) {
    if (event.key === "Escape") { event.preventDefault(); event.stopPropagation(); anchor.focus(); onClose(); return; }
    if (event.key !== "Enter" || event.isComposing) return;
    event.preventDefault();
    const icon = typed ?? (query.trim() ? shown[0]?.[0] : undefined);
    if (icon) pick(icon);
  }
  onMount(() => { requestAnimationFrame(() => input?.focus()); });
</script>

<FloatingMenu {anchor} label={t("Choose an icon")} width={320} maxHeight={360} preferred="below" {onClose}>
  <div class="picker">
    <div class="bar">
      <input class="st-input" bind:this={input} bind:value={query} onkeydown={keydown} aria-label={t("Search icons")} placeholder={t("Search icons")} />
      {#if current}<button type="button" class="at-quiet" onclick={() => pick("")}>{t("Remove")}</button>{/if}
    </div>
    <div class="grid">
      {#each shown as [icon, name] (icon)}
        <button type="button" aria-label={name} onclick={() => pick(icon)}>{icon}</button>
      {:else}<p class="at-meta">{t("No results")}</p>{/each}
    </div>
  </div>
</FloatingMenu>

<style>
  .picker { display: flex; flex-direction: column; gap: 6px; min-height: 0; padding: 8px; }
  .bar { display: flex; gap: 4px; }
  .grid { display: grid; grid-template-columns: repeat(auto-fill, minmax(34px, 1fr)); gap: 2px; min-height: 0; overflow-y: auto; }
  .grid button { height: 34px; border-radius: calc(6px * var(--round)); font-size: 20px; line-height: 1; }
  .grid button:hover, .grid button:focus-visible { background: var(--raised-hover); }
  p { grid-column: 1 / -1; padding: 8px; }
  @media (pointer: coarse), (width < 720px) {
    .grid { grid-template-columns: repeat(auto-fill, minmax(44px, 1fr)); }
    .grid button { height: 44px; }
  }
</style>
