<script lang="ts">
  import { iconOf } from "../../lib/atlas/labels";
  import type { AtlasNode } from "../../lib/atlas/tree";
  import Icon from "../Icon.svelte";

  /** What a thing is: its own emoji, or the glyph of its kind in the colour of that kind. */
  let {entry, size = "row"}: {
    entry: {kind: AtlasNode["kind"]; type?: string | undefined; icon?: string | undefined};
    /** `row` is a bare glyph, `tile` sits on a tinted square, `hero` heads a page. */
    size?: "row" | "tile" | "hero";
  } = $props();
  const kind = $derived(entry.kind === "page" && entry.type === "milestone" ? "milestone" : entry.kind);
  const pixels = $derived({row: 16, tile: 18, hero: 26}[size]);
</script>

<span class="kind is-{size}" class:emoji={!!entry.icon} style:--kind={`var(--kind-${kind})`} aria-hidden="true">
  {#if entry.icon}{entry.icon}{:else}<Icon name={iconOf(entry)} size={pixels} stroke={1.8}/>{/if}
</span>

<style>
  .kind { display: grid; place-items: center; flex: none; width: 18px; height: 18px; color: var(--kind); font-size: 15px; line-height: 1; }
  .is-tile { width: 34px; height: 34px; border-radius: calc(9px * var(--round)); font-size: 19px; background: color-mix(in srgb, var(--kind) 15%, transparent); }
  .is-hero { width: 56px; height: 56px; border-radius: calc(14px * var(--round)); font-size: 44px; background: color-mix(in srgb, var(--kind) 15%, transparent); }
  /* An emoji brings its own colours, so what is under it stays neutral. */
  .is-tile.emoji { background: var(--line-strong); }
  .is-hero.emoji { background: none; }
</style>
