<script lang="ts">
  import { themeState } from "../../lib/theme.svelte";
  import PrismCompanions from "./PrismCompanions.svelte";
  import PrismComposerRim from "./PrismComposerRim.svelte";

  interface Props {
    placement: "above" | "inside";
    running: boolean;
    hideCompanions?: boolean;
  }

  let { placement, running, hideCompanions = false }: Props = $props();
</script>

{#if placement === "above"}
  {#if themeState.current === "obsidian-prism" && themeState.prism.companions}
    <PrismCompanions {running} hidden={hideCompanions} />
  {/if}
{:else}
  {#if themeState.current === "obsidian-prism" && themeState.prism.shaders}
    <PrismComposerRim {running} />
  {/if}
{/if}
