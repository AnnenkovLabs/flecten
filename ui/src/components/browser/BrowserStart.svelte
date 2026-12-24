<script lang="ts">
  import type { BrowserMode, BrowserState } from "../../../../shared/browser";
  import type { BrowserProfile } from "../../../../shared/browser-library";
  import { profileName } from "../../lib/browser-library/logins";
  import { formatNumber } from "../../lib/format";
  import { t } from "../../lib/i18n.svelte";
  import SelectBox from "../SelectBox.svelte";

  interface Props {
    state: BrowserState | undefined;
    profiles: readonly BrowserProfile[];
    onOpen: (mode: BrowserMode, options: { profile?: string; extensions?: boolean }) => void;
  }

  let { state: browser, profiles, onOpen }: Props = $props();

  let without = $state(false);
  /** Empty keeps the one this project used last. */
  let profile = $state("");
  const options = () => ({
    ...(profile ? { profile } : {}),
    ...(without ? { extensions: false } : {}),
  });

  const megabytes = (bytes: number) => formatNumber(Math.round(bytes / 1_000_000));
</script>

<div class="start">
  {#if browser?.status === "installing" && browser.install}
    <h3>{t("Installing {0}", [browser.install.name])}</h3>
    <progress value={browser.install.received} max={browser.install.total} aria-label={t("Installing {0}", [browser.install.name])}></progress>
    <p class="numbers">{t("{0} of {1} MB", [megabytes(browser.install.received), megabytes(browser.install.total)])}</p>
  {:else if browser?.status === "installing" || browser?.status === "starting"}
    <p role="status">{t("Starting the browser…")}</p>
  {:else if browser?.status === "failed"}
    <h3>{t("The browser did not start")}</h3>
    {#if browser.error}<p class="error" role="alert">{browser.error}</p>{/if}
    <button class="st-btn" type="button" onclick={() => onOpen(browser.mode, options())}>{t("Try again")}</button>
  {:else}
    <h3>{t("Open a page")}</h3>
    <div class="modes">
      <button class="mode" type="button" onclick={() => onOpen("browse", options())}>
        <strong>{t("Browse sites")}</strong>
        <span>{t("Read, search and use websites.")}</span>
      </button>
      <button class="mode" type="button" onclick={() => onOpen("devtools", options())}>
        <strong>{t("Inspect with DevTools")}</strong>
        <span>{t("Console, network and styles of a page.")}</span>
      </button>
    </div>
    {#if profiles.length > 1}
      <div class="profiles" role="radiogroup" aria-label={t("Profile")}>
        <span>{t("Profile")}</span>
        {#each [{ id: "", name: t("Last used") }, ...profiles.map((entry) => ({ id: entry.id, name: profileName(entry) }))] as entry (entry.id)}
          <button type="button" role="radio" aria-checked={profile === entry.id} onclick={() => (profile = entry.id)}>{entry.name}</button>
        {/each}
      </div>
    {/if}
    <div class="extensions">
      <SelectBox variant="all" checked={without} label={t("Without extensions")} caption={t("Without extensions")} onchange={(checked) => (without = checked)} />
    </div>
  {/if}
</div>

<style>
  .start {
    display: flex;
    flex: 1;
    flex-direction: column;
    align-items: center;
    justify-content: safe center;
    gap: 12px;
    min-width: 0;
    min-height: 0;
    padding: 24px;
    overflow-y: auto;
    text-align: center;
  }

  h3 {
    color: var(--text);
    font-size: 16px;
    font-weight: 600;
    line-height: 1.3;
  }

  p {
    color: var(--muted);
    font-size: 13px;
  }

  .numbers {
    font-variant-numeric: tabular-nums;
  }

  .error {
    max-width: 52ch;
    color: var(--error);
    line-height: 1.5;
    overflow-wrap: anywhere;
    user-select: text;
  }

  progress {
    width: min(260px, 100%);
    height: 4px;
    border: 0;
    border-radius: 999px;
    overflow: hidden;
    appearance: none;
    background: var(--raised);
  }

  progress::-webkit-progress-bar {
    background: var(--raised);
  }

  progress::-webkit-progress-value {
    background: var(--primary);
  }

  progress::-moz-progress-bar {
    background: var(--primary);
  }

  .modes {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(190px, 1fr));
    gap: 8px;
    width: min(460px, 100%);
  }

  .mode {
    display: flex;
    flex-direction: column;
    gap: 4px;
    padding: 12px 14px;
    border-radius: calc(10px * var(--round));
    background: var(--surface);
    box-shadow: inset 0 0 0 1px var(--line);
    text-align: start;
    transition: background var(--t-touch) var(--ease);
  }

  .profiles {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: center;
    gap: 4px;
    color: var(--muted);
    font-size: 12px;
  }

  .profiles span {
    margin-right: 4px;
  }

  .profiles button {
    height: 26px;
    padding: 0 10px;
    border-radius: calc(6px * var(--round));
    color: var(--muted);
    font-size: 12px;
  }

  .profiles button[aria-checked="true"] {
    background: var(--raised);
    color: var(--text);
  }

  /* The box sits in the middle of the column, not at its end. */
  .extensions :global(.select) {
    margin: 0;
  }

  .mode:hover {
    background: var(--raised);
  }

  .mode strong {
    color: var(--text);
    font-size: 13px;
    font-weight: 600;
  }

  .mode span {
    color: var(--muted);
    font-size: 12px;
    line-height: 1.45;
    text-wrap: pretty;
  }
</style>
