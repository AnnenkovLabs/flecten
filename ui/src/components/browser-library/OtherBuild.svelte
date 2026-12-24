<script lang="ts">
  import type { ExtensionOffer } from "../../../../shared/browser-library";
  import { BROWSERS, type Mode } from "../../lib/browser-library/extensions";
  import { formatNumber } from "../../lib/format";
  import { t } from "../../lib/i18n.svelte";

  interface Props {
    /** The browser a package is still needed for. */
    mode: Mode;
    candidates: ExtensionOffer["candidates"];
    adaptable: boolean;
    /** The chosen address or `adapt`; empty until the person settles. The program never picks. */
    other: string;
  }

  let { mode, candidates, adaptable, other = $bindable() }: Props = $props();
  const id = $props.id();
  let choice = $state("");
  let address = $state("");

  $effect(() => {
    other = choice === "address" ? address : choice;
  });
</script>

<fieldset class="bl-choice">
  <legend class="st-label">{t("Which one for {0}?", [BROWSERS[mode]])}</legend>
  {#each candidates as candidate (candidate.from)}
    <label>
      <input type="radio" name={id} value={candidate.from} bind:group={choice} />
      <span class="bl-copy">
        <strong>{candidate.name}</strong>
        <span>{t("{0}, users: {1}", [candidate.author, formatNumber(candidate.users)])}</span>
      </span>
    </label>
  {/each}
  <label>
    <input type="radio" name={id} value="address" bind:group={choice} />
    <span class="bl-copy"><strong>{t("Another address")}</strong></span>
  </label>
  {#if choice === "address"}
    <input class="st-input" maxlength="4096" autocomplete="off" spellcheck="false" aria-label={t("Store address for {0}", [BROWSERS[mode]])} placeholder={t("Store address for {0}", [BROWSERS[mode]])} bind:value={address} />
  {/if}
  {#if adaptable}
    <label>
      <input type="radio" name={id} value="adapt" bind:group={choice} />
      <span class="bl-copy">
        <strong>{t("Try the same package")}</strong>
        <span>{t("Adapted, parts may not work")}</span>
      </span>
    </label>
  {/if}
</fieldset>
