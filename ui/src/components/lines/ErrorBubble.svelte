<script lang="ts">
  import { t } from "../../lib/i18n.svelte";
  import { compactContext,continueTask } from "../../lib/run/intents";
  import { classifyErrorCard,type ErrorItem } from "../../lib/run-errors";
  import { settings } from "../../lib/settings.svelte";

  let {item,onRepeat}:{item:ErrorItem;onRepeat:(prompt?:string)=>void}=$props();
  const card=$derived(classifyErrorCard(item));
</script>
<div class="bubble err" role="alert">
  <span><strong>{card.title}</strong> {card.description}</span>
  <div class="ln-row">
    {#if card.action==="providers"}
      <button class="st-btn" onclick={()=>void settings.openPanel("providers")}>{t("Open Providers")}</button>
    {:else if card.action==="compact"}
      <button class="st-btn" onclick={() => compactContext(undefined)}>{t("Compact context")}</button>
    {/if}
    {#if (card.action==="providers" || card.action==="retry") && !item.returned}
      <button class="st-btn" onclick={()=>onRepeat()}>{t("Retry")}</button>
    {:else if card.action==="continue" || card.action==="compact"}
      <button class="st-btn" onclick={() => continueTask(undefined)}>{t("Continue")}</button>
    {/if}
  </div>
</div>
<style>
  .err {display:grid;gap:8px}
</style>
