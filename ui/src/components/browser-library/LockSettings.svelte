<script lang="ts">
  import type { VaultState } from "../../../../shared/browser-library";
  import { library } from "../../lib/browser-library/api";
  import { problemText } from "../../lib/browser-library/load.svelte";
  import { formatNumber } from "../../lib/format";
  import { t } from "../../lib/i18n.svelte";
  import SettingsRow from "../settings/SettingsRow.svelte";
  import { escapes } from "./escapes";

  let { vault, refresh }: { vault: VaultState; refresh: () => Promise<void> } = $props();
  const uid = $props.id();
  let form = $state<"set" | "change" | "remove">();
  let current = $state("");
  let next = $state("");
  let repeat = $state("");
  let minutes = $state(10);
  let busy = $state(false);
  let error = $state("");

  const on = $derived(vault.key === "password");
  const status = $derived(
    !on
      ? vault.key === "keychain"
        ? t("Off. The key is kept in the system keychain.")
        : t("Off. The key is kept in a private file on this computer.")
      : vault.lockAfterMinutes
        ? t("On. Locks after this many minutes without use: {0}", [formatNumber(vault.lockAfterMinutes)])
        : t("On. Stays open until you lock it or quit."),
  );
  const mismatch = $derived(Boolean(repeat) && repeat !== next);
  /** Changing may keep the password and only move the minutes. */
  const ready = $derived(
    form === "set"
      ? Boolean(next) && next === repeat
      : Boolean(current) && (form === "remove" || next === repeat),
  );

  function open(kind: typeof form): void {
    form = kind;
    current = next = repeat = error = "";
    minutes = vault.key === "password" ? vault.lockAfterMinutes : 10;
  }

  async function run(work: () => Promise<unknown>): Promise<void> {
    busy = true;
    error = "";
    try {
      await work();
      open(undefined);
      await refresh();
    } catch (problem) {
      error = problemText(problem);
    } finally {
      busy = false;
    }
  }

  function submit(event: SubmitEvent): void {
    event.preventDefault();
    const change = {
      action: "vault.password" as const,
      ...(on ? { current } : {}),
      next: form === "remove" ? "" : next || current,
      lockAfterMinutes: Math.min(1440, Math.max(0, Math.round(minutes || 0))),
    };
    void run(() => library(change, 60_000));
  }
</script>

<div class="st-group">
  <h3 class="st-group-title">{t("Lock")}</h3>
  <div class="st-card">
    <SettingsRow title={t("Lock with a password")} description={status}>
      {#if on}
        <button class="st-btn st-btn--quiet st-btn--sm" type="button" disabled={busy} onclick={() => void run(() => library({ action: "vault.lock" }))}>{t("Lock now")}</button>
        <button class="st-btn st-btn--quiet st-btn--sm" type="button" aria-expanded={form === "change"} onclick={() => open("change")}>{t("Change")}</button>
        <button class="st-btn st-btn--quiet st-btn--sm" type="button" aria-expanded={form === "remove"} onclick={() => open("remove")}>{t("Remove lock")}</button>
      {:else}
        <button class="st-btn st-btn--quiet st-btn--sm" type="button" aria-expanded={form === "set"} onclick={() => open("set")}>{t("Set a password")}</button>
      {/if}
    </SettingsRow>
    {#if form}
      <form class="bl-form bl-pad" onsubmit={submit} use:escapes={() => open(undefined)}>
        {#if form === "set"}
          <p class="bl-flag">{t("Nobody can restore this password. If you forget it, the saved logins, contacts and passkeys cannot be opened.")}</p>
        {/if}
        {#if on}
          <div class="st-field">
            <label class="st-label" for={`${uid}-current`}>{t("Current password")}</label>
            <input id={`${uid}-current`} class="st-input" type="password" autocomplete="off" maxlength="1000" bind:value={current} />
          </div>
        {/if}
        {#if form !== "remove"}
          <div class="st-field">
            <label class="st-label" for={`${uid}-next`}>{t("New password")}</label>
            <input id={`${uid}-next`} class="st-input" type="password" autocomplete="new-password" maxlength="1000" placeholder={form === "change" ? t("Leave empty to keep it") : ""} bind:value={next} />
          </div>
          <div class="st-field">
            <label class="st-label" for={`${uid}-repeat`}>{t("Repeat the new password")}</label>
            <input id={`${uid}-repeat`} class="st-input" type="password" autocomplete="new-password" maxlength="1000" aria-invalid={mismatch ? "true" : undefined} bind:value={repeat} />
            {#if mismatch}<span class="st-error" role="alert">{t("The passwords differ.")}</span>{/if}
          </div>
          <div class="st-field">
            <label class="st-label" for={`${uid}-minutes`}>{t("Lock after, minutes")}</label>
            <input id={`${uid}-minutes`} class="st-input st-input--number" type="number" min="0" max="1440" aria-describedby={`${uid}-minutes-hint`} bind:value={minutes} />
            <span class="st-hint" id={`${uid}-minutes-hint`}>{t("0 keeps it open until you quit.")}</span>
          </div>
        {/if}
        {#if error}<p class="st-error" role="alert">{error}</p>{/if}
        <div class="bl-actions">
          <button class="st-btn st-btn--quiet" type="button" onclick={() => open(undefined)}>{t("Cancel")}</button>
          <button class="st-btn" class:st-btn--primary={form !== "remove"} class:st-btn--danger={form === "remove"} type="submit" disabled={busy || !ready}>
            {form === "remove" ? t("Remove lock") : t("Save")}
          </button>
        </div>
      </form>
    {:else if error}
      <p class="st-row st-error" role="alert">{error}</p>
    {/if}
  </div>
</div>
