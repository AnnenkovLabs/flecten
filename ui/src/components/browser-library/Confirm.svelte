<script lang="ts">
  import { onMount } from "svelte";
  import { t } from "../../lib/i18n.svelte";

  interface Props {
    question: string;
    action: string;
    disabled?: boolean;
    onConfirm: () => void;
    onCancel: () => void;
  }

  let { question, action, disabled = false, onConfirm, onCancel }: Props = $props();
  let cancel = $state<HTMLButtonElement>();

  onMount(() => cancel?.focus());

  function keydown(event: KeyboardEvent): void {
    if (event.key !== "Escape") return;
    // Escape answers the question and leaves the settings open.
    event.preventDefault();
    event.stopPropagation();
    onCancel();
  }
</script>

<div class="st-confirm" role="alertdialog" aria-label={question} tabindex="-1" onkeydown={keydown}>
  <span>{question}</span>
  <div class="st-confirm-actions">
    <button bind:this={cancel} class="st-btn st-btn--quiet st-btn--sm" type="button" onclick={onCancel}>{t("Cancel")}</button>
    <button class="st-btn st-btn--danger st-btn--sm" type="button" {disabled} onclick={onConfirm}>{action}</button>
  </div>
</div>
