<script lang="ts">
  import { t } from "../../../lib/i18n.svelte";
  import { add } from "../../../lib/mcp/add.svelte";
  import { nav } from "../../../lib/mcp/servers.svelte";
  import DraftCard from "./DraftCard.svelte";

  const current = $derived(add.queue[add.step]);

  function next(): void {
    if (add.step + 1 < add.queue.length) add.step += 1;
    else nav.back();
  }
</script>

{#if current}
  <p class="st-hint" role="status">{t("Server {0} of {1}", [add.step + 1, add.queue.length])}</p>
  {#key current.id}
    <DraftCard draft={current} onDone={next} onSkip={next} />
  {/key}
{/if}
