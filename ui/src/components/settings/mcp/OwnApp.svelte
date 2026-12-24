<script lang="ts">
  import { tick } from "svelte";
  import type { McpServerDetail } from "../../../../../shared/mcp";
  import { t } from "../../../lib/i18n.svelte";
  import type { ConnectionForm } from "../../../lib/mcp/connection";
  import CopyButton from "../../CopyButton.svelte";
  import SecretInput from "./SecretInput.svelte";

  /** Sign-in through an app the person made themselves, for services that do not register one. */
  let { detail, form, needed }: { detail: McpServerDetail; form: ConnectionForm; needed: boolean } = $props();
  let opened = $state(false);
  let field = $state<HTMLInputElement>();
  // A typed id keeps the group open while the problem that opened it goes away.
  const shown = $derived(needed || Boolean(detail.clientId) || form.clientId !== "" || opened);

  async function open(): Promise<void> {
    opened = true;
    await tick();
    field?.focus();
  }
</script>

{#if shown}
  <div class="own" role="group" aria-label={t("Use my own app for sign-in")}>
    <span class="st-hint">{t("Create an app in the settings of the service, allow this address there, then enter its id.")}</span>
    {#if detail.redirect}
      <div class="st-field">
        <span class="st-label">{t("Address to allow")}</span>
        <div class="mcp-input-row">
          <code class="mcp-code address">{detail.redirect}</code>
          <CopyButton text={detail.redirect} label={t("Copy")} />
        </div>
      </div>
    {/if}
    <label class="st-field"><span class="st-label">{t("App id")}</span><input class="st-input" data-mcp-focus="clientId" bind:this={field} bind:value={form.clientId} spellcheck="false" autocomplete="off" /></label>
    <div class="st-field">
      <span class="st-label">{t("App secret")}</span>
      <div class="mcp-input-row">
        {#if !detail.clientSecret || form.secret.action === "replace"}
          <SecretInput bind:value={form.secret.value} aria-label={t("App secret")} />
        {:else}
          <code class="saved" class:is-removed={form.secret.action === "remove"}>••••••••</code>
        {/if}
        {#if detail.clientSecret}
          {#if form.secret.action === "keep"}
            <button class="st-btn st-btn--quiet" type="button" onclick={() => (form.secret.action = "replace")}>{t("Replace")}</button>
            <button class="st-btn st-btn--quiet" type="button" onclick={() => (form.secret.action = "remove")}>{t("Remove")}</button>
          {:else}
            <button class="st-btn st-btn--quiet" type="button" onclick={() => (form.secret = { action: "keep", value: "" })}>{t("Cancel")}</button>
          {/if}
        {/if}
      </div>
      <span class="st-hint under">{t("Only if the service gives one.")}</span>
    </div>
  </div>
{:else}
  <button class="mcp-link link" type="button" onclick={open}>{t("Use my own app for sign-in")}</button>
{/if}

<style>
  .own { display: flex; flex-direction: column; gap: 10px; padding-top: 12px; border-top: 1px solid var(--line); }
  .address { flex: 1; min-width: 0; }
  .saved { flex: 1; color: var(--muted); font-size: 12px; }
  .saved.is-removed { text-decoration: line-through; }
  .under { margin-top: -2px; }
  .link { align-self: flex-start; }
</style>
