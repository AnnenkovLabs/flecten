<script lang="ts">
  import { t } from "../../lib/i18n.svelte";
  import { moveInList } from "../../lib/settings/navigation";
  import Icon from "../Icon.svelte";

  interface Props {
    value: string;
    label: string;
    placeholder?: string;
    class?: string;
    field?: string;
    input?: HTMLInputElement | null;
    results?: () => HTMLElement | null | undefined;
    onEnter?: () => void;
  }

  let {
    value = $bindable(), label, placeholder = label, class: className = "", field,
    input = $bindable(null), results, onEnter,
  }: Props = $props();
  const id = $props.id();

  function clear(): void {
    value = "";
    input?.focus();
  }

  function handleKeydown(event: KeyboardEvent): void {
    if (event.isComposing || event.keyCode === 229) return;
    if (event.key === "Escape" && value) {
      event.preventDefault();
      event.stopPropagation();
      clear();
    } else if (event.key === "Enter" && onEnter) {
      event.preventDefault();
      onEnter();
    } else if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      const group = results?.();
      if (group) moveInList(event, group, "button:enabled");
    }
  }
</script>

<div class="st-search {className}">
  <label for={id}><Icon name="search" size={14} /></label>
  <input
    {id}
    bind:this={input}
    bind:value
    {placeholder}
    aria-label={label}
    data-settings-field={field}
    onkeydown={handleKeydown}
  />
  {#if value}
    <button class="st-search-clear" type="button" aria-label={t("Clear search")} onclick={clear}>
      <Icon name="x" size={13} />
    </button>
  {/if}
</div>

<style>
  .st-search { min-width: 0; }
  label { display: grid; place-items: center; }
  .st-search:has(input:focus-visible) {
    outline: 2px solid var(--primary);
    outline-offset: 1px;
  }
  .st-search-clear {
    width: var(--control-sm-h);
    height: var(--control-sm-h);
    margin-inline-end: -8px;
  }
  .st-search-clear:focus-visible { outline-offset: -2px; }
</style>
