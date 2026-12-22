<script lang="ts">
  import { REASONING_EFFORTS } from "../../../../shared/reasoning-effort";
  import type { ReasoningChoice } from "../../lib/types";

  /** Six rising bars; "none" lights no bar, "auto" lights all of them softly. */
  let { level }: { level: ReasoningChoice } = $props();
  const lit = $derived(level === "auto" ? 6 : REASONING_EFFORTS.indexOf(level));
</script>

<svg class="effort-glyph" class:is-auto={level === "auto"} width="15" height="12" viewBox="0 0 15 12" aria-hidden="true">
  {#each [3, 4.6, 6.2, 7.8, 9.4, 11] as height, index (index)}
    <rect class:is-lit={index < lit} x={index * 2.6} y={12 - height} width="1.6" {height} rx="0.8" />
  {/each}
</svg>

<style>
  .effort-glyph { flex: none; fill: currentColor; }
  rect { opacity: 0.24; }
  rect.is-lit { opacity: 1; }
  .is-auto rect.is-lit { opacity: 0.55; }
</style>
