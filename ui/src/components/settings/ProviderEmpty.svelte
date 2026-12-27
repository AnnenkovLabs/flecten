<script lang="ts">
  import { t } from "../../lib/i18n.svelte";
  import { FEATURED_PROVIDERS } from "../../lib/onboarding-providers";
  import { settings } from "../../lib/settings.svelte";
  import ChatGptSignIn from "../ChatGptSignIn.svelte";
  import ProviderGlyph from "../ProviderGlyph.svelte";

  const featured = FEATURED_PROVIDERS.filter((provider) => !provider.local);
</script>

<section class="provider-empty" aria-labelledby="provider-empty-title">
  <header>
    <h3 id="provider-empty-title">{t("Connect a model")}</h3>
    <p>{t("Choose a service from the catalog or connect your own server.")} {t("Your key stays on this device.")}</p>
  </header>

  <ChatGptSignIn variant="row" />

  <div class="services">
    {#each featured as provider (provider.id)}
      <button class="service" type="button" disabled={settings.discovering} onclick={() => settings.addReady(provider.id)}>
        <ProviderGlyph id={provider.id} baseUrl={provider.baseUrl} title={provider.name} size={22} />
        <span>{provider.name}</span>
      </button>
    {/each}
  </div>

  <div class="more">
    <button class="st-btn st-btn--quiet st-btn--sm" type="button" onclick={() => settings.openAdd("ready")}>{t("From catalog")}</button>
    <button class="st-btn st-btn--quiet st-btn--sm" type="button" onclick={() => settings.openAdd("custom")}>{t("Custom server")}</button>
  </div>
</section>

<style>
  .provider-empty {
    display: flex;
    flex-direction: column;
    gap: 20px;
    width: min(100%, 560px);
    margin: clamp(24px, 9vh, 88px) auto 24px;
  }

  h3 {
    margin: 0 0 6px;
    color: var(--text);
    font-size: 20px;
    font-weight: 600;
    text-wrap: balance;
  }

  p {
    margin: 0;
    color: var(--muted);
    font-size: 14px;
    line-height: 1.5;
    text-wrap: pretty;
  }

  .services {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(160px, 1fr));
    gap: 8px;
  }

  .service {
    display: flex;
    align-items: center;
    gap: 10px;
    min-height: 48px;
    padding: 0 12px;
    border: 1px solid var(--line);
    border-radius: 10px;
    background: transparent;
    color: var(--text);
    font: inherit;
    font-size: 14px;
    text-align: left;
    cursor: pointer;
  }

  .service:hover:not(:disabled) {
    background: var(--raised);
  }

  .service:disabled {
    cursor: default;
    opacity: 0.6;
  }

  .more {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }
</style>
