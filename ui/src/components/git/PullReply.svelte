<script lang="ts">
  import { t } from "../../lib/i18n.svelte";
  import Spinner from "./Spinner.svelte";

  /** A text field with its send button; the text stays when GitHub refuses it. */
  let { label, button, disabled, onSend, onCancel }: {
    label: string;
    button: string;
    disabled: boolean;
    onSend: (body: string) => Promise<boolean>;
    onCancel?: () => void;
  } = $props();

  let body = $state("");
  let sending = $state(false);

  async function send(): Promise<void> {
    sending = true;
    if (await onSend(body.trim())) {
      body = "";
      onCancel?.();
    }
    sending = false;
  }
</script>

<div class="pr-field">
  <!-- svelte-ignore a11y_autofocus -->
  <textarea class="st-textarea" aria-label={label} placeholder={label} maxlength={60000} autofocus={Boolean(onCancel)} bind:value={body}></textarea>
  <div class="pr-row">
    <button class="st-btn st-btn--sm" type="button" aria-busy={sending} disabled={disabled || sending || !body.trim()} onclick={send}>
      {#if sending}<Spinner />{/if}{button}
    </button>
    {#if onCancel}
      <button class="st-btn st-btn--sm st-btn--quiet" type="button" disabled={sending} onclick={onCancel}>{t("Cancel")}</button>
    {/if}
  </div>
</div>
