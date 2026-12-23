<script lang="ts">
  import { untrack } from "svelte";
  import { t } from "../../lib/i18n.svelte";
  import Icon from "../Icon.svelte";

  interface Props {
    quote: string;
    /** Empty while the comment is being written for the first time. */
    comment?: string;
    /** Absent: the comment is sent already and only shown. */
    onSave?: ((comment: string) => void) | undefined;
    onRemove?: (() => void) | undefined;
    onCancel?: (() => void) | undefined;
  }

  let { quote, comment = "", onSave, onRemove, onCancel }: Props = $props();
  let value = $state(untrack(() => comment));
  let editing = $state(untrack(() => !comment));

  function done(): void {
    editing = false;
    value = comment;
    onCancel?.();
  }

  function save(): void {
    if (!value.trim()) return;
    onSave?.(value.trim());
    editing = false;
  }

  function keydown(event: KeyboardEvent): void {
    if (event.isComposing) return;
    if (event.key === "Escape") {
      event.preventDefault();
      event.stopPropagation();
      done();
    } else if (event.key === "Enter" && !event.shiftKey) {
      event.preventDefault();
      save();
    }
  }

  const focus = (node: HTMLTextAreaElement) => node.focus({ preventScroll: true });
</script>

<div class="note">
  {#if quote}<blockquote>{quote}</blockquote>{/if}
  {#if editing && onSave}
    <textarea
      class="note-input"
      rows="2"
      maxlength="4000"
      aria-label={t("Comment")}
      placeholder={t("What should change here?")}
      bind:value
      onkeydown={keydown}
      use:focus
    ></textarea>
    <div class="note-actions">
      <button class="st-btn st-btn--quiet" type="button" onclick={done}>{t("Cancel")}</button>
      <button class="st-btn" type="button" disabled={!value.trim()} onclick={save}>{t("Save")}</button>
    </div>
  {:else}
    <div class="note-line">
      <p>{comment}</p>
      {#if onSave}
        <button class="st-icon-btn" type="button" aria-label={t("Edit comment")} data-tooltip={t("Edit comment")}
          onclick={() => ((value = comment), (editing = true))}><Icon name="edit" size={13} /></button>
        <button class="st-icon-btn" type="button" aria-label={t("Remove comment")} data-tooltip={t("Remove comment")}
          onclick={onRemove}><Icon name="x" size={13} /></button>
      {/if}
    </div>
  {/if}
</div>

<style>
  .note {
    display: grid;
    gap: 6px;
    margin-block: 4px 10px;
    padding-inline-start: 10px;
    border-inline-start: 2px solid var(--line-strong);
    font-size: 13px;
  }
  blockquote {
    display: -webkit-box;
    margin: 0;
    overflow: hidden;
    color: var(--muted);
    overflow-wrap: anywhere;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 2;
    line-clamp: 2;
  }
  .note-line { display: flex; align-items: flex-start; gap: 4px; }
  p {
    flex: 1;
    min-width: 0;
    margin: 0;
    padding-block: 3px;
    color: var(--text);
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }
  .note-input {
    width: 100%;
    padding: 6px 8px;
    border: 0;
    border-radius: calc(8px * var(--round));
    background: var(--raised);
    box-shadow: 0 0 0 1px var(--line-strong);
    color: var(--text);
    font: inherit;
    resize: vertical;
    field-sizing: content;
    max-block-size: 200px;
  }
  .note-input:focus-visible { outline: 2px solid var(--primary); outline-offset: 0; }
  .note-actions { display: flex; justify-content: flex-end; gap: 6px; }
</style>
