<script lang="ts">
  import { t } from "../../lib/i18n.svelte";
  import { settingsSection } from "../../lib/motion";
  import { tabKeydown } from "../../lib/settings/navigation";
  import ContactsTab from "./ContactsTab.svelte";
  import ExtensionsTab from "./ExtensionsTab.svelte";
  import HistoryTab from "./HistoryTab.svelte";
  import PasswordsTab from "./PasswordsTab.svelte";
  import PrivacyTab from "./PrivacyTab.svelte";
  import "./library.css";
  import "./logins.css";

  type Tab = "passwords" | "contacts" | "extensions" | "history" | "privacy";

  let tab = $state<Tab>("passwords");
  const tabs = $derived<{ id: Tab; label: string }[]>([
    { id: "passwords", label: t("Passwords") },
    { id: "contacts", label: t("Contacts") },
    { id: "extensions", label: t("Extensions") },
    { id: "history", label: t("History") },
    { id: "privacy", label: t("Privacy") },
  ]);
</script>

<section class="settings-section browser-library" aria-labelledby="settings-browser">
  <h2 id="settings-browser">{t("Browser")}</h2>
  <div class="bl-tabs" role="tablist" aria-label={t("Browser sections")}>
    {#each tabs as entry (entry.id)}
      <button
        class="bl-tab"
        class:is-on={tab === entry.id}
        id={`browser-tab-${entry.id}`}
        type="button"
        role="tab"
        aria-selected={tab === entry.id}
        aria-controls="browser-panel"
        tabindex={tab === entry.id ? 0 : -1}
        onclick={() => (tab = entry.id)}
        onkeydown={tabKeydown}
      >
        {entry.label}
      </button>
    {/each}
  </div>

  <!-- Each tab is built anew, so what one of them showed is gone once it is left. -->
  <div class="bl-panel" id="browser-panel" role="tabpanel" aria-labelledby={`browser-tab-${tab}`} use:settingsSection={tab}>
    {#if tab === "passwords"}
      <PasswordsTab />
    {:else if tab === "contacts"}
      <ContactsTab />
    {:else if tab === "extensions"}
      <ExtensionsTab />
    {:else if tab === "history"}
      <HistoryTab />
    {:else}
      <PrivacyTab />
    {/if}
  </div>
</section>
