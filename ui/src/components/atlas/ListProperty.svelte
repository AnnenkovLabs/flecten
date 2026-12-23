<script lang="ts">
  import { tick } from "svelte";
  import { t } from "../../lib/i18n.svelte";
  import Combobox from "../controls/Combobox.svelte";
  import Icon from "../Icon.svelte";

  let { values, suggestions = [], chips = false, addLabel, limit, maxlength, onchange }: {
    values: string[];
    suggestions?: string[];
    /** Short values: chips, and a comma adds as Enter does. Paths keep their commas. */
    chips?: boolean;
    addLabel: string;
    limit: number;
    maxlength: number;
    onchange: (values: string[]) => void;
  } = $props();
  let host: HTMLDivElement;
  let draft = $state("");
  const options = $derived(suggestions.filter(v => !values.includes(v)).map(value => ({ value, label: value })));
  const full = $derived(values.length >= limit);
  function add(value = draft) {
    const item = value.trim();
    draft = "";
    if (item && !full && !values.includes(item)) onchange([...values, item]);
  }
  function keydown(event: KeyboardEvent) {
    if (event.isComposing || !(event.key === "Enter" || (chips && event.key === ",")) || !(event.target instanceof HTMLInputElement)) return;
    event.preventDefault();
    add();
  }
  async function remove(index: number) {
    onchange(values.filter((_, i) => i !== index));
    await tick();
    const buttons = host.querySelectorAll<HTMLButtonElement>("li button");
    (buttons[Math.min(index, buttons.length - 1)] ?? host.querySelector("input"))?.focus();
  }
</script>

<!-- svelte-ignore a11y_no_static_element_interactions (Catches Enter and comma from the input inside.) -->
<div class="list" bind:this={host} onkeydown={keydown}>
  {#if values.length}
    <ul class:chips>
      {#each values as item, index}
        <li>
          <span>{item}</span>
          <button type="button" aria-label={t("Remove {0}", [item])} onclick={() => remove(index)}><Icon name="x" size={12} /></button>
        </li>
      {/each}
    </ul>
  {/if}
  {#if options.length}
    <Combobox class="st-input" aria-label={addLabel} placeholder={addLabel} bind:value={draft} {options} {maxlength} disabled={full} onchoose={add} />
  {:else}
    <input class="st-input" aria-label={addLabel} placeholder={addLabel} bind:value={draft} {maxlength} disabled={full} />
  {/if}
</div>

<style>
  .list {display:grid;gap:6px;min-width:0}
  ul {display:grid;gap:2px;list-style:none;margin:0;padding:0}
  ul.chips {display:flex;flex-wrap:wrap;gap:4px}
  li {display:flex;align-items:center;justify-content:space-between;gap:4px;min-width:0;color:var(--text-2);overflow-wrap:anywhere}
  .chips li {max-width:100%;padding-left:9px;border-radius:calc(16px * var(--round));background:var(--raised)}
  li span {min-width:0}
  button {display:grid;place-items:center;flex:none;width:24px;height:24px;border-radius:50%;color:var(--muted)}
  button:hover:not(:disabled) {background:var(--raised-hover);color:var(--text)}
  @media(width < 720px) {button {width:44px;height:44px}}
</style>
