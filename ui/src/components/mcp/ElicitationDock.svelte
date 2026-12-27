<script lang="ts">
  import { elicitationPlace } from "../../lib/settings/elicitation-place.svelte";
  import { extensions } from "../../lib/settings/extensions.svelte";
  import ElicitationCard from "./ElicitationCard.svelte";

  /** Server requests belong to no chat, so the oldest one stands above whichever composer is open. */
  const requests = $derived(extensions.mcp?.elicitation ?? []);
</script>

{#if requests[0]}
  <div class="e-dock" {@attach elicitationPlace.dock}>
    {#key requests[0].id}
      <ElicitationCard request={requests[0]} total={requests.length} />
    {/key}
  </div>
{/if}

<style>
  .e-dock {
    position: relative;
    z-index: 2;
    width: 100%;
    max-width: calc(var(--content-w) + 56px);
    margin-inline: auto;
    padding: 10px clamp(12px, 3vi, 28px) 2px;
  }
</style>
