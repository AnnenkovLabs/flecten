<script lang="ts">
  import type { LoginItem } from "../../../../shared/browser-library";
  import { monogram } from "../../lib/browser-library/logins";
  import { formatNumber } from "../../lib/format";
  import { t } from "../../lib/i18n.svelte";
  import { moveInList } from "../../lib/settings/navigation";

  interface Props {
    logins: readonly LoginItem[];
    selected: string;
    onSelect: (id: string) => void;
  }

  let { logins, selected, onSelect }: Props = $props();
  /** Enough to scroll; a search reaches the rest of a large vault. */
  const DRAWN = 200;
  const drawn = $derived(logins.slice(0, DRAWN));
  let list = $state<HTMLUListElement>();

  export function focus(id: string): void {
    const at = drawn.findIndex((login) => login.id === id);
    list?.querySelectorAll<HTMLButtonElement>(".bl-row")[Math.max(0, at)]?.focus();
  }
</script>

<ul class="bl-list" bind:this={list} aria-label={t("Logins")}>
  {#each drawn as login (login.id)}
    <li>
      <button
        class="bl-row"
        type="button"
        aria-current={login.id === selected ? "true" : undefined}
        onclick={() => onSelect(login.id)}
        onkeydown={(event) => moveInList(event, list ?? null, ".bl-row")}
      >
        <span class="bl-mono" aria-hidden="true">{monogram(login)}</span>
        <span class="bl-copy">
          <strong>{login.title || login.sites[0]}</strong>
          <span>{login.username || login.sites[0]}</span>
        </span>
        {#if login.weak || login.reused}
          <span class="bl-flag">{login.weak ? t("Weak") : t("Reused")}</span>
        {/if}
      </button>
    </li>
  {/each}
  {#if logins.length > DRAWN}
    <li class="st-hint bl-rest">{t("Search to reach the other {0}.", [formatNumber(logins.length - DRAWN)])}</li>
  {/if}
</ul>
