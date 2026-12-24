<script lang="ts">
  import { ask } from "../../lib/browser-library/api";
  import { problemText } from "../../lib/browser-library/load.svelte";
  import { linesOf } from "../../lib/browser-library/logins";
  import { t } from "../../lib/i18n.svelte";
  import CopyButton from "../CopyButton.svelte";
  import Icon from "../Icon.svelte";

  let { id, onFail }: { id: string; onFail: () => void } = $props();
  /** Fetched on unfolding and dropped on folding. */
  let previous = $state<string[]>();
  let error = $state("");

  async function toggle(open: boolean): Promise<void> {
    previous = undefined;
    error = "";
    if (!open) return;
    try {
      previous = linesOf((await ask("secret", { action: "logins.reveal", id, what: "previous" })).value);
    } catch (problem) {
      error = problemText(problem);
      onFail();
    }
  }
</script>

<details class="bl-previous" ontoggle={(event) => void toggle(event.currentTarget.open)}>
  <summary class="st-row">
    <span class="st-row-title bl-grow">{t("Previous passwords")}</span>
    <Icon name="chevron-down" size={14} class="st-chevron" />
  </summary>
  {#if error}
    <p class="st-row st-error" role="alert">{error}</p>
  {:else if previous && !previous.length}
    <p class="st-row st-hint">{t("No previous passwords.")}</p>
  {:else if previous}
    <ul>
      {#each previous as password, at (at)}
        <li class="st-row">
          <span class="bl-value bl-secret bl-grow">{password}</span>
          <CopyButton secret text={password} label={t("Copy password")} />
        </li>
      {/each}
    </ul>
  {/if}
</details>
