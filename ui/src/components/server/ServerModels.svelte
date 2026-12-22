<script lang="ts">
  import { t } from "../../lib/i18n.svelte";
  import { call } from "../../lib/server/api";
  import { server } from "../../lib/server/store.svelte";
  import { settings } from "../../lib/settings.svelte";
  import { toast } from "../../lib/toast.svelte";
  import SettingsRow from "../settings/SettingsRow.svelte";

  let open = $state(false);
  let busy = $state(false);
  let picked = $state<string[]>([]);
  const onServer = $derived(server.info?.providers ?? []);
  const here = $derived((settings.info?.providers ?? []).filter((p) => p.keySource === "stored" || p.keySource === "command" || p.keySource === "env"));
  const name = (id: string) => settings.info?.providers.find((p) => p.id === id)?.name ?? id;

  async function copy() {
    busy = true;
    const ok = await server.run(() => call("server.providers.copy", { providers: picked }));
    busy = false;
    if (!ok) return;
    open = false;
    picked = [];
    await server.load();
    toast.show(t("Keys copied to the server."));
  }
</script>

<div class="st-group">
  <h3 class="st-group-title">{t("Models on the server")}</h3>
  <div class="st-card">
    <SettingsRow title={onServer.length ? onServer.map(name).join(", ") : t("No models yet")} description={onServer.length ? "" : t("Lines on the server need a provider with a key to answer.")}>
      <button class="st-btn st-btn--sm" type="button" aria-expanded={open} onclick={() => (open = !open)}>{t("Copy keys from this computer")}</button>
    </SettingsRow>
    {#if open}
      {#each here as provider (provider.id)}
        {@const copyable = provider.keySource === "stored"}
        <label class="st-switch st-row">
          <span class="st-switch-copy">
            <strong>{provider.name}</strong>
            <span>{copyable ? (onServer.includes(provider.id) ? t("Already on the server. Copying replaces its key.") : "") : provider.keySource === "command" ? t("Sign in on the server") : t("Set the key on the server")}</span>
          </span>
          <input type="checkbox" value={provider.id} disabled={!copyable || busy} bind:group={picked} />
          <span class="st-switch-track" aria-hidden="true"></span>
        </label>
      {:else}
        <p class="st-row st-hint">{t("No keys on this computer to copy.")}</p>
      {/each}
      <div class="st-row actions">
        <button class="st-btn st-btn--quiet st-btn--sm" type="button" onclick={() => (open = false)}>{t("Cancel")}</button>
        <button class="st-btn st-btn--primary st-btn--sm" type="button" disabled={!picked.length || busy} onclick={copy}>{t("Copy")}</button>
      </div>
    {/if}
  </div>
</div>

<style>
  .actions { justify-content: flex-end; }
</style>
