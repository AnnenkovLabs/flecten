<script lang="ts">
  import type { Snippet } from "svelte";
  import type { IconName } from "../../lib/types";
  import Icon from "../Icon.svelte";

  /** A place with nothing in it yet: what will appear here, and the way to make it. */
  let {icon, text, children}: {icon: IconName; text: string; children?: Snippet} = $props();
</script>

<div class="empty">
  <span class="tile" aria-hidden="true"><Icon name={icon} size={24} stroke={1.6}/></span>
  <p>{text}</p>
  {@render children?.()}
</div>

<style>
  .empty { display: grid; justify-items: center; gap: 16px; padding: 64px 16px; text-align: center; }
  .tile { display: grid; place-items: center; width: 52px; height: 52px; border-radius: calc(14px * var(--round)); color: var(--text-2); background: var(--at-card); box-shadow: var(--at-shadow); }
  p { margin: 0; max-width: 44ch; color: var(--text-2); font-size: 14.5px; line-height: 1.6; text-wrap: balance; }
</style>
