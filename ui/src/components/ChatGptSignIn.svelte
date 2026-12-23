<script lang="ts">
  import { chatgpt } from "../lib/chatgpt.svelte";
  import { t } from "../lib/i18n.svelte";
  import ProviderGlyph from "./ProviderGlyph.svelte";

  /** "row" offers ChatGPT as a provider, "add" is the last row of the account list. */
  let { variant = "add", compact = false }: { variant?: "row" | "add"; compact?: boolean } = $props();

  const login = $derived(chatgpt.state.login);
  const issue = $derived(chatgpt.loginIssue);
  const pending = $derived(login.state === "pending" ? login : undefined);
</script>

{#snippet actions()}
  {#if pending}
    <button class="st-btn st-btn--quiet st-btn--sm" type="button" onclick={() => chatgpt.openAgain(pending.url)}>
      {t("Open again")}
    </button>
    <button class="st-btn st-btn--quiet st-btn--sm" type="button" onclick={() => chatgpt.cancel()}>{t("Cancel")}</button>
  {:else if issue}
    <button class="st-btn st-btn--quiet st-btn--sm" type="button" onclick={() => chatgpt.login()}>{t("Try again")}</button>
  {:else if variant === "row"}
    <button class="st-btn st-btn--primary st-btn--sm" type="button" onclick={() => chatgpt.login()}>{t("Sign in")}</button>
  {:else}
    <button class="st-btn st-btn--quiet st-btn--sm" type="button" onclick={() => chatgpt.login()}>{t("Add account")}</button>
  {/if}
{/snippet}

{#snippet message()}
  {#if pending}
    <span class="note" role="status">{t("Finish signing in in your browser")}</span>
  {/if}
  {#if issue}
    <span class="note is-error" role="alert">{issue}</span>
  {/if}
{/snippet}

<div class="chatgpt-sign-in" class:is-row={variant === "row"} class:is-compact={compact}>
  {#if variant === "row"}
    <ProviderGlyph id="chatgpt" title="ChatGPT" size={24} />
    <span class="main">
      <span class="name">ChatGPT</span>
      {#if pending || issue}
        {@render message()}
      {:else}
        <span class="note">{t("Your Plus, Pro or Team plan. Models and voice input, no API key.")}</span>
      {/if}
    </span>
    <span class="actions">{@render actions()}</span>
  {:else}
    {@render message()}
    <span class="actions">{@render actions()}</span>
  {/if}
</div>

<style>
  .chatgpt-sign-in {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px 12px;
  }

  .is-row {
    flex: none;
    flex-wrap: nowrap;
    min-height: 58px;
    padding: 8px 10px;
  }

  .is-compact {
    min-height: 0;
    padding: 0;
  }

  .main {
    display: flex;
    flex: 1;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
  }

  .name {
    color: var(--text);
    font-size: 13px;
    font-weight: 500;
  }

  .note {
    color: var(--muted);
    font-size: 12px;
    line-height: 1.45;
    overflow-wrap: anywhere;
  }

  .is-error {
    color: var(--error);
  }

  .actions {
    display: flex;
    flex: none;
    gap: 8px;
  }
</style>
