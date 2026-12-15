<script lang="ts">
  import { tick } from "svelte";
  import { t } from "../../lib/i18n.svelte";
  import Icon from "../Icon.svelte";

  let { onAdd }: { onAdd: (title: string) => void } = $props();
  let title = $state("");
  let editing = $state(false);
  let trigger = $state<HTMLButtonElement>();
  let input = $state<HTMLInputElement>();

  async function open(): Promise<void> {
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

  function submit(event: SubmitEvent): void {
    event.preventDefault();
    if (!title.trim()) return;
    onAdd(title.trim());
    void close();
  }
</script>

<div class="kb-add-box">
  {#if editing}
    <form class="kb-quick-form" onsubmit={submit}>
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
      </div>
    </form>
  {:else}
    <button class="kb-add-trigger" bind:this={trigger} type="button" onclick={open}>
      <Icon name="plus" size={14} /><span>{t("Add task")}</span>
    </button>
  {/if}
</div>
