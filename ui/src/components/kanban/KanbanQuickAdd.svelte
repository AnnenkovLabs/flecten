<script lang="ts">
  import { tick } from "svelte";
  import { t } from "../../lib/i18n.svelte";
  import Icon from "../Icon.svelte";

  let { onAdd, onFull }: { onAdd: (title: string) => void; onFull: (title: string) => void } = $props();
  let title = $state("");
  let editing = $state(false);
  let trigger = $state<HTMLButtonElement>();
  let input = $state<HTMLInputElement>();

  export async function open(): Promise<void> {
    editing = true;
    await tick();
    input?.focus();
  }

  async function close(): Promise<void> {
    title = "";
    editing = false;
    await tick();
    trigger?.focus();
  }

  /** The field stays open for the next task. */
  function submit(event: SubmitEvent): void {
    event.preventDefault();
    if (!title.trim()) return;
    onAdd(title.trim());
    title = "";
    input?.focus();
  }

  function full(): void {
    onFull(title.trim());
    title = "";
    editing = false;
  }

  /** Leaving an empty field closes it; typed text stays. */
  function left(event: FocusEvent & { currentTarget: HTMLFormElement }): void {
    if (!title.trim() && !event.currentTarget.contains(event.relatedTarget as Node | null)) editing = false;
  }
</script>

<div class="kb-add-box">
  {#if editing}
    <form class="kb-quick-form" onsubmit={submit} onfocusout={left}>
      <input
        class="kb-quick-input"
        bind:this={input}
        bind:value={title}
        aria-label={t("Task title")}
        placeholder={t("Task title")}
        maxlength={160}
        onkeydown={(event) => {
          if (event.key !== "Escape") return;
          event.stopPropagation();
          if (event.isComposing) return;
          event.preventDefault();
          void close();
        }}
      />
      <div class="kb-quick-actions">
        <button class="kb-btn kb-btn--primary" type="submit" disabled={!title.trim()}>{t("Add")}</button>
        <button class="kb-btn" type="button" onclick={close}>{t("Cancel")}</button>
        <button class="kb-icon-btn kb-quick-full" type="button" aria-haspopup="dialog" aria-label={t("Open full form")}
          data-tooltip={t("Open full form")} onclick={full}><Icon name="expand" size={14} /></button>
      </div>
    </form>
  {:else}
    <button class="kb-add-trigger" bind:this={trigger} type="button" onclick={open}>
      <Icon name="plus" size={14} /><span>{t("Add task")}</span>
    </button>
  {/if}
</div>
