<script lang="ts">
  import { APP_VERSION } from "../../lib/app-version";
  import { t } from "../../lib/i18n.svelte";
  import { server } from "../../lib/server/store.svelte";
  import CopyButton from "../CopyButton.svelte";
  import SettingsRow from "../settings/SettingsRow.svelte";

  // `releases/latest` is a 404 while only pre-releases exist, so the command names this build's own tag.
  const command = `curl -fsSL https://github.com/AnnenkovLabs/flecten/releases/download/v${APP_VERSION}/server.sh | sudo bash`;
  const reasons = {
    bad_address: () => t("That address does not look right. Use the https address the server printed."),
    unreachable: () => t("The server did not answer. Check that it is running and that this computer can reach it."),
    tls: () => t("This computer does not trust the server's certificate. Use exactly the address the server printed."),
    bad_code: () => t("The server did not accept the pairing code. A code works once, so ask the server for a new one."),
    version: () => t("The server runs another version of Flecten. Update the server or this app so they match."),
    refused: () => t("The server refused this computer. Ask its owner to allow it, or pair again with a new code."),
  } as const;
  const uid = $props.id();
  let url = $state("");
  let code = $state("");
  let pending = $state(false);
  let failed = $state(false);
  const ready = $derived(!!url.trim() && !!code.trim() && !pending);

  async function connect(event: SubmitEvent) {
    event.preventDefault();
    if (!ready) return;
    pending = true;
    failed = false;
    const ok = await server.pair(url.trim(), code.trim());
    pending = false;
    failed = !ok;
    if (ok) code = "";
  }
</script>

<p class="st-section-description">{t("A server keeps your lines and GitHub working while this computer is off.")}</p>
<div class="st-card">
  <SettingsRow stacked title={t("Run this on your server")} description={t("It needs Debian or Ubuntu and prints an address and a pairing code.")}>
    <div class="command">
      <code class="st-mono">{command}</code>
      <CopyButton text={command} label={t("Copy command")} />
    </div>
  </SettingsRow>
</div>
<form class="st-group" onsubmit={connect}>
  <div class="st-card">
    <SettingsRow title={t("Server address")}>
      <input id="{uid}-url" class="st-input" type="url" inputmode="url" autocomplete="off" spellcheck="false" placeholder="https://" aria-label={t("Server address")} aria-invalid={failed} bind:value={url} />
    </SettingsRow>
    <SettingsRow title={t("Pairing code")}>
      <input id="{uid}-code" class="st-input" autocomplete="off" spellcheck="false" aria-label={t("Pairing code")} aria-invalid={failed} bind:value={code} />
    </SettingsRow>
  </div>
  {#if failed}
    <div class="problem" role="alert">
      {#if server.errorCode}
        <p class="st-error">{reasons[server.errorCode]()}</p>
      {:else}
        <p class="st-error">{t("Could not connect. Check the address and the pairing code, then try again. A code works once, so ask the server for a new one if it was already used.")}</p>
        {#if server.error}<p class="st-hint">{server.error}</p>{/if}
      {/if}
    </div>
  {/if}
  <div class="actions">
    <button class="st-btn st-btn--primary" type="submit" disabled={!ready} aria-busy={pending}>{pending ? t("Connecting") : t("Connect")}</button>
  </div>
</form>

<style>
  .command { display: flex; align-items: center; gap: 8px; min-width: 0; padding: 6px 6px 6px 10px; border-radius: calc(8px * var(--round)); background: var(--bg); box-shadow: inset 0 0 0 1px var(--line); }
  .command code { flex: 1; min-width: 0; overflow-wrap: anywhere; font-size: 12px; line-height: 1.5; color: var(--text-2); }
  .st-group { gap: var(--space-3); }
  .problem { display: grid; gap: 2px; }
  .problem p { margin: 0; }
  .actions { display: flex; }
</style>
