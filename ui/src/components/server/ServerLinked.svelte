<script lang="ts">
  import { t } from "../../lib/i18n.svelte";
  import { server } from "../../lib/server/store.svelte";
  import SettingsRow from "../settings/SettingsRow.svelte";
  import MoveLines from "./MoveLines.svelte";
  import ServerClones from "./ServerClones.svelte";
  import ServerModels from "./ServerModels.svelte";
  import ServerShares from "./ServerShares.svelte";

  const link = $derived(server.link);
  const status = $derived(link?.status ?? "none");
  const label = $derived(
    status === "online" ? t("Online") : status === "connecting" ? t("Connecting") : status === "refused" ? t("Removed from the server") : t("Offline"),
  );
  const name = $derived(link?.serverName ?? (link?.url ? new URL(link.url).host : ""));
  const detail = $derived([link?.url ? new URL(link.url).host : "", link?.serverVersion ?? ""].filter(Boolean).join(" · "));
  let confirming = $state(false);

  async function disconnect() {
    confirming = false;
    await server.leave();
  }
</script>

<div class="st-card">
  <SettingsRow title={name} description={detail}>
    <span class="state {status}" role="status"><span class="dot" aria-hidden="true"></span>{label}</span>
    {#if confirming}
      <button class="st-btn st-btn--quiet st-btn--sm" type="button" onclick={() => (confirming = false)}>{t("Cancel")}</button>
      <button class="st-btn st-btn--danger st-btn--sm" type="button" onclick={disconnect}>{t("Disconnect")}</button>
    {:else}
      <button class="st-btn st-btn--quiet st-btn--sm" type="button" onclick={() => (status === "refused" ? void disconnect() : (confirming = true))}>{status === "refused" ? t("Forget this server") : t("Disconnect")}</button>
    {/if}
  </SettingsRow>
  {#if confirming}
    <p class="st-row st-hint">{t("Lines stay on the server. This computer stops sharing projects with it.")}</p>
  {/if}
  {#if status === "refused"}
    <p class="st-row st-hint" role="alert">{t("This computer was removed from the server. Forget it here, then connect again with a new pairing code.")}</p>
  {:else if status === "offline"}
    <p class="st-row st-hint" role="status">{t("Flecten cannot reach the server and keeps trying. Check that the server is running and has internet.")}{#if link?.error} {link.error}{/if}</p>
  {/if}
</div>
{#if server.error}<p class="st-error" role="alert">{server.error}</p>{/if}
{#if status === "online"}
  <MoveLines />
  <ServerShares />
  <ServerModels />
  <ServerClones />
{:else if status !== "refused"}
  <ServerShares />
{/if}

<style>
  .state { display: inline-flex; align-items: center; gap: 8px; color: var(--text-2); font-size: 12.5px; white-space: nowrap; }
  .dot { width: 7px; height: 7px; border-radius: 50%; background: var(--muted); }
  .online .dot { background: var(--success); }
  .connecting .dot { background: var(--warning); }
  .offline .dot, .refused .dot { background: var(--error); }
  @media (prefers-reduced-motion: no-preference) { .connecting .dot { animation: pulse 1s ease-in-out infinite alternate; } }
  @keyframes pulse { to { opacity: 0.35; } }
</style>
