<script lang="ts">
  import { t } from "../../lib/i18n.svelte";
  import type { VoiceInput } from "../../lib/composer/voice-input.svelte";

  let { voice }: { voice: VoiceInput } = $props();
</script>

{#if voice.failed && !voice.active}
  <div class="voice-retry" role="status">
    <span>{t("The recording is kept.")}</span>
    <button class="st-btn st-btn--sm" type="button" onclick={() => void voice.retry()}>{t("Retry")}</button>
    <button class="st-btn st-btn--quiet st-btn--sm" type="button" onclick={() => voice.discard()}>{t("Discard recording")}</button>
  </div>
{/if}

<style>
  .voice-retry {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-2);
    margin-bottom: var(--space-2);
    padding-inline: var(--space-1);
    color: var(--text-2);
    font-size: 12px;
  }
  .voice-retry span {
    margin-right: auto;
  }
</style>
