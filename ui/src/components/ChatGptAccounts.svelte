<script lang="ts">
  import type { ChatGptAccount, ChatGptPriority } from "../../../shared/chatgpt";
  import { chatgpt } from "../lib/chatgpt.svelte";
  import { leftTone, moment, resetText, windowLeft, windowName } from "../lib/chatgpt-format";
  import { t } from "../lib/i18n.svelte";
  import { radioKeydown } from "../lib/settings/navigation";
  import ChatGptSignIn from "./ChatGptSignIn.svelte";

  let { removable = false }: { removable?: boolean } = $props();

  let confirming = $state("");
  const accounts = $derived(chatgpt.state.accounts);
  const now = $derived(chatgpt.now);

  const priorities = $derived<{ value: ChatGptPriority; label: string }[]>([
    { value: "burn_first", label: t("Burn first") },
    { value: "normal", label: t("Neutral priority") },
    { value: "preserve", label: t("Preserve") },
  ]);

  function limitText(account: ChatGptAccount): string {
    const until = account.limitedUntil;
    return until === undefined
      ? t("Limit reached")
      : t("Limit reached, back at {0}", [moment(until, now)]);
  }
</script>

<div class="chatgpt-accounts">
  {#if accounts.length > 0}
    <ul>
      {#each accounts as account (account.id)}
        <li>
          <div class="who">
            <span class="email" data-tooltip={account.email}>{account.email}</span>
            <span class="plan">{account.plan}</span>
            <span class="end">
              {#if account.id === chatgpt.active?.id}<span class="in-use">{t("In use")}</span>{/if}
              {#if removable && confirming !== account.id}
                <button class="st-btn st-btn--quiet st-btn--sm" type="button" onclick={() => (confirming = account.id)}>
                  {t("Remove")}
                </button>
              {/if}
            </span>
          </div>
          {#if removable && accounts.length > 1}
            <div class="style-switch priority" role="radiogroup" aria-label={t("Priority of {0}", [account.email])}>
              {#each priorities as option (option.value)}
                {@const checked = account.priority === option.value}
                <button type="button" role="radio" aria-checked={checked} tabindex={checked ? 0 : -1} onclick={() => void chatgpt.prioritize(account.id, option.value)} onkeydown={radioKeydown}>{option.label}</button>
              {/each}
            </div>
          {/if}
          {#if account.state === "signed_out"}
            <div class="signed-out">
              <span class="note">{t("Signed out")}</span>
              <button class="st-btn st-btn--quiet st-btn--sm" type="button" onclick={() => chatgpt.login()}>
                {t("Sign in again")}
              </button>
            </div>
          {:else}
            {#if account.state === "limited" && (account.limitedUntil ?? Infinity) > now}
              <p class="note" data-tone="warning">{limitText(account)}</p>
            {/if}
            {#each account.windows as window (window.minutes)}
              {@const left = windowLeft(window, now)}
              <div class="window">
                <span class="span">{windowName(window.minutes)}</span>
                <progress max="100" value={left} aria-label={t("{0}: {1}% left", [windowName(window.minutes), left])}></progress>
                <span class="left" data-tone={leftTone(left)}>{left}%</span>
                {#if window.resetAt !== undefined && window.resetAt > now}
                  <span class="reset">{resetText(window.resetAt, now)}</span>
                {/if}
              </div>
            {/each}
          {/if}
          {#if removable && confirming === account.id}
            <div class="st-confirm-actions">
              <span class="st-hint">{t("Remove “{0}”?", [account.email])}</span>
              <button class="st-btn st-btn--quiet st-btn--sm" type="button" onclick={() => (confirming = "")}>{t("Cancel")}</button>
              <button
                class="st-btn st-btn--danger st-btn--sm"
                type="button"
                onclick={() => { confirming = ""; void chatgpt.remove(account.id); }}
              >{t("Remove")}</button>
            </div>
          {/if}
        </li>
      {/each}
    </ul>
  {/if}
  {#if accounts.length > 1}
    <p class="note">{t("When one runs out, the next one takes over.")}</p>
    <label class="pooled">
      <input type="checkbox" bind:checked={chatgpt.pooled} />
      <span>{t("Show the total for all accounts")}</span>
    </label>
  {/if}
  <ChatGptSignIn />
</div>

<style>
  .chatgpt-accounts,
  ul,
  li {
    display: flex;
    flex-direction: column;
    min-width: 0;
  }

  .chatgpt-accounts {
    gap: 12px;
  }

  ul {
    gap: 16px;
    margin: 0;
    padding: 0;
    list-style: none;
  }

  li {
    gap: 6px;
  }

  .who {
    display: flex;
    align-items: center;
    gap: 8px;
    min-height: 24px;
    font-size: 13px;
  }

  .email {
    overflow: hidden;
    min-width: 0;
    color: var(--text);
    font-weight: 500;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .plan {
    flex: none;
    color: var(--muted);
    font-size: 12px;
    text-transform: capitalize;
  }

  .end {
    display: flex;
    flex: none;
    align-items: center;
    gap: 10px;
    margin-inline-start: auto;
  }

  .priority {
    align-self: flex-start;
  }

  .in-use {
    color: var(--text-2);
    font-size: 12px;
  }

  .signed-out {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }

  .note {
    margin: 0;
    color: var(--muted);
    font-size: 12px;
    line-height: 1.45;
  }

  .pooled {
    display: flex;
    align-items: center;
    gap: 8px;
    width: fit-content;
    color: var(--text-2);
    font-size: 12px;
    line-height: 1.4;
    cursor: pointer;
  }

  .window {
    display: grid;
    grid-template-columns: 56px minmax(0, 1fr) 4ch;
    align-items: center;
    column-gap: 10px;
    color: var(--muted);
    font-size: 12px;
    font-variant-numeric: tabular-nums;
    line-height: 18px;
  }

  .left {
    color: var(--text-2);
    text-align: end;
  }

  .reset {
    grid-column: 2 / -1;
    font-size: 11px;
    line-height: 14px;
  }

  [data-tone="warning"] {
    color: var(--warning);
  }

  [data-tone="error"] {
    color: var(--error);
  }

  progress {
    appearance: none;
    width: 100%;
    height: 4px;
    overflow: hidden;
    border: 0;
    border-radius: 999px;
    background: var(--line-strong);
  }

  progress::-webkit-progress-bar {
    background: var(--line-strong);
  }

  progress::-webkit-progress-value {
    border-radius: 999px;
    background: var(--text);
  }
</style>
