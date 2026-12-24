<script lang="ts">
  import { onMount } from "svelte";
  import type { BrowserPrivacy } from "../../../../shared/browser-library";
  import { ask, library } from "../../lib/browser-library/api";
  import { Load } from "../../lib/browser-library/load.svelte";
  import { t } from "../../lib/i18n.svelte";
  import ListState from "./ListState.svelte";

  let { refresh }: { refresh: () => Promise<void> } = $props();
  const privacy = new Load(() => ask("privacy", { action: "privacy.get" }));
  type Flag = "hideUsernames" | "hideEmails" | "hideContacts";

  const flags = $derived<{ key: Flag; title: string }[]>([
    { key: "hideUsernames", title: t("Hide usernames from the model") },
    { key: "hideEmails", title: t("Hide emails from the model") },
    { key: "hideContacts", title: t("Hide contacts from the model") },
  ]);

  async function reload(): Promise<void> {
    await privacy.load();
    if (privacy.error) await refresh();
  }

  async function set(current: BrowserPrivacy, key: Flag, on: boolean): Promise<void> {
    await privacy.change(() => library({ action: "privacy.save", privacy: { ...current, [key]: on } }));
  }

  onMount(() => void reload());
</script>

<div class="bl-stack">
  <ListState loaded={privacy.value !== undefined} error={privacy.error} onRetry={reload}>
    {#if privacy.value}
      {@const current = privacy.value}
      <div class="st-card">
        {#each flags as flag (flag.key)}
          <label class="st-switch st-row">
            <span class="st-switch-copy"><strong>{flag.title}</strong></span>
            <input type="checkbox" role="switch" checked={current[flag.key]} disabled={privacy.busy} onchange={(event) => void set(current, flag.key, event.currentTarget.checked)} />
            <span class="st-switch-track" aria-hidden="true"></span>
          </label>
        {/each}
      </div>
    {/if}
  </ListState>
  <p class="st-group-note">{t("Passwords, one-time codes and passkeys are always hidden from the model.")}</p>
</div>
