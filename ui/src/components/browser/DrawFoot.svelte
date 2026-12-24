<script lang="ts">
  import type { Drawing } from "../../lib/browser/draw";
  import { t } from "../../lib/i18n.svelte";

  interface Props {
    drawing: Drawing;
    onContinue: () => void;
    onDiscard: () => void;
  }

  let { drawing, onContinue, onDiscard }: Props = $props();
</script>

<div class="draw-foot">
  {#if drawing.asking}
    <p role="alert">{t("Throw the drawing away?")}</p>
    <button class="st-btn st-btn--quiet st-btn--sm" type="button" onclick={onDiscard}>{t("Discard")}</button>
    <button class="st-btn st-btn--primary st-btn--sm" type="button" onclick={() => (drawing.asking = false)}>
      {t("Keep drawing")}
    </button>
  {:else}
    <input
      bind:value={drawing.text}
      class="st-input"
      maxlength="20000"
      aria-label={t("What should change?")}
      placeholder={t("What should change?")}
      disabled={drawing.sending}
    />
    <button class="st-btn st-btn--primary st-btn--sm" type="button" disabled={drawing.sending} onclick={onContinue}>
      {t("Continue")}
    </button>
  {/if}
</div>

<style>
  .draw-foot {
    display: flex;
    flex: none;
    align-items: center;
    gap: 8px;
    /* As high as the line it replaces, so the picture does not move when the page is paused. */
    min-height: 40px;
    padding: 4px 8px 6px 12px;
  }

  input {
    flex: 1;
    min-width: 0;
    height: var(--control-sm-h);
    min-height: 0;
  }

  p {
    flex: 1;
    min-width: 0;
    color: var(--text);
    font-size: 13px;
  }
</style>
