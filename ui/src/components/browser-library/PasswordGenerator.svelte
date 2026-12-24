<script lang="ts">
  import { onMount } from "svelte";
  import { ask } from "../../lib/browser-library/api";
  import { problemText } from "../../lib/browser-library/load.svelte";
  import { t } from "../../lib/i18n.svelte";
  import SelectBox from "../SelectBox.svelte";

  let { onPassword }: { onPassword: (value: string) => void } = $props();
  const id = $props.id();
  let characters = $state(20);
  let wordCount = $state(4);
  let digits = $state(true);
  let symbols = $state(true);
  let words = $state(false);
  let error = $state("");
  let turn = 0;

  async function generate(): Promise<void> {
    const mine = ++turn;
    error = "";
    try {
      const length = words ? wordCount : characters;
      const secret = await ask("secret", { action: "logins.generate", length, digits, symbols, words });
      if (mine === turn) onPassword(secret.value);
    } catch (problem) {
      if (mine === turn) error = problemText(problem);
    }
  }

  function set(change: () => void): void {
    change();
    void generate();
  }

  onMount(() => void generate());
</script>

<div class="bl-generator" role="group" aria-label={t("Password generator")}>
  <label class="bl-line" for={id}>
    <span class="st-hint">{words ? t("Words: {0}", [wordCount]) : t("Characters: {0}", [characters])}</span>
    {#if words}
      <input {id} class="bl-grow" type="range" min="3" max="12" value={wordCount} oninput={(event) => set(() => (wordCount = Number(event.currentTarget.value)))} />
    {:else}
      <input {id} class="bl-grow" type="range" min="8" max="64" value={characters} oninput={(event) => set(() => (characters = Number(event.currentTarget.value)))} />
    {/if}
  </label>
  <div class="bl-line">
    <SelectBox variant="all" label={t("Words")} caption={t("Words")} checked={words} onchange={(on) => set(() => (words = on))} />
    <SelectBox variant="all" label={t("Digits")} caption={t("Digits")} checked={digits} onchange={(on) => set(() => (digits = on))} />
    <SelectBox variant="all" label={t("Symbols")} caption={t("Symbols")} checked={symbols} onchange={(on) => set(() => (symbols = on))} />
    <button class="st-btn st-btn--quiet st-btn--sm bl-end" type="button" onclick={() => void generate()}>{t("Another one")}</button>
  </div>
  {#if error}<p class="st-error" role="alert">{error}</p>{/if}
</div>
