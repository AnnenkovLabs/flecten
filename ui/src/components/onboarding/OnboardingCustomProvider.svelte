<script lang="ts">
  import { cleanProviderBaseUrl } from "../../../../shared/provider-url";
  import { modelsCount } from "../../lib/format";
  import { radioKeydown } from "../../lib/settings/navigation";
  import { t } from "../../lib/i18n.svelte";
  import type { OnboardingStore } from "../../lib/onboarding.svelte";
  import { apiKeyPrivacy } from "../../lib/twin/privacy.svelte";
  import { PROTOCOLS } from "../../lib/settings-utils";
  import Select from "../controls/Select.svelte";
  import Icon from "../Icon.svelte";

  interface Props {
    store: OnboardingStore;
  }

  let { store }: Props = $props();
  let showCustomKey = $state(false);
  const cleanedCustomUrl = $derived(cleanProviderBaseUrl(store.custom.baseUrl));

  function normalizeCustomUrl(): void {
    if (cleanedCustomUrl.ok && cleanedCustomUrl.changed) {
      store.custom.baseUrl = cleanedCustomUrl.baseUrl;
    }
  }
</script>

<div class="custom-fields">
  <div class="field-wrap">
    <input
      class="ob-input"
      aria-label={t("API URL")}
      bind:value={store.custom.baseUrl}
      onblur={normalizeCustomUrl}
      disabled={store.custom.discovering}
      placeholder="https://api.example.com/v1"
      spellcheck="false"
    />
    {#if cleanedCustomUrl.ok && cleanedCustomUrl.changed}
      <span class="field-hint">{t("Will use {0}", [cleanedCustomUrl.baseUrl])}</span>
    {/if}
  </div>

  <div class="key-wrap" use:apiKeyPrivacy={showCustomKey}>
    <input
      class="ob-input key-input"
      aria-label={t("API key")}
      type={showCustomKey ? "text" : "password"}
      bind:value={store.custom.apiKey}
      disabled={store.custom.discovering}
      placeholder={t("API key (optional for local)")}
      autocomplete="off"
      spellcheck="false"
    />
    <button
      class="key-eye"
      type="button"
      aria-label={showCustomKey ? t("Hide API key") : t("Show API key")}
      onclick={() => { showCustomKey = !showCustomKey; }}
    >
      <Icon name={showCustomKey ? "eye-off" : "eye"} size={15} />
    </button>
  </div>

  <div class="protocol-row" role="radiogroup" aria-label={t("Protocol")}>
    <button
      class="proto-pill"
      class:is-on={store.custom.protocol === "auto"}
      type="button"
      role="radio"
      tabindex={store.custom.protocol === "auto" ? 0 : -1}
      onkeydown={radioKeydown}
      aria-checked={store.custom.protocol === "auto"}
      disabled={store.custom.discovering}
      onclick={() => { store.custom.protocol = "auto"; }}
    >
      {t("Auto")}
    </button>
    {#each PROTOCOLS as protocol}
      <button
        class="proto-pill"
        class:is-on={store.custom.protocol === protocol.value}
        type="button"
        role="radio"
        tabindex={store.custom.protocol === protocol.value ? 0 : -1}
        onkeydown={radioKeydown}
        aria-checked={store.custom.protocol === protocol.value}
        disabled={store.custom.discovering}
        onclick={() => { store.custom.protocol = protocol.value; }}
      >
        {protocol.short}
      </button>
    {/each}
  </div>

  <div class="model-line">
    {#if store.customModels.length > 0}
      <Select
        class="ob-input model-select"
        aria-label={t("Default model")}
        bind:value={store.custom.model}
        options={store.customModels}
        placeholder={t("Select a model")}
      />
    {:else}
      <input
        class="ob-input model-input"
        aria-label={t("Default model")}
        bind:value={store.custom.model}
        disabled={store.custom.discovering}
        placeholder={t("Model ID")}
        spellcheck="false"
      />
    {/if}
    <button
      class="inline-link"
      type="button"
      disabled={store.custom.discovering || store.custom.baseUrl.trim().length === 0}
      onclick={() => void store.discoverCustom()}
    >
      {store.custom.discovering ? t("Scanning API…") : t("Find models")}
    </button>
  </div>

  {#if store.custom.discovered}
    <p class="status-ok" role="status">
      {t("Found {0}", [modelsCount(Object.keys(store.custom.discovered.models).length)])}
    </p>
  {/if}
</div>

<style>
  .custom-fields {
    display: flex;
    flex-direction: column;
    gap: 12px;
  }

  .field-wrap {
    display: flex;
    flex-direction: column;
    gap: 5px;
  }

  .field-hint {
    color: var(--muted);
    font-size: 12px;
  }

  .ob-input {
    width: 100%;
    height: 44px;
    padding: 0 14px;
    border: 0;
    border-radius: calc(10px * var(--round));
    outline: 0;
    background: color-mix(in srgb, var(--text) 4%, transparent);
    color: var(--text);
    font-size: 14px;
    box-shadow: inset 0 0 0 1px color-mix(in srgb, var(--text) 9%, transparent);
    transition: box-shadow 140ms var(--ease);
  }

  .ob-input::placeholder {
    color: var(--muted);
  }

  .ob-input:focus {
    box-shadow: inset 0 0 0 1px color-mix(in srgb, var(--primary) 65%, transparent);
  }

  .key-wrap {
    position: relative;
    display: flex;
    align-items: center;
  }

  .key-input {
    padding-right: 40px;
  }

  .key-eye {
    position: absolute;
    right: 6px;
    display: grid;
    place-items: center;
    width: 32px;
    height: 32px;
    color: var(--muted);
    transition: color 140ms var(--ease);
  }

  .protocol-row {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }

  .proto-pill {
    height: 28px;
    padding: 0 10px;
    border-radius: 999px;
    color: var(--muted);
    font-size: 12px;
    box-shadow: inset 0 0 0 1px color-mix(in srgb, var(--text) 9%, transparent);
    transition:
      color 140ms var(--ease),
      box-shadow 140ms var(--ease),
      background 140ms var(--ease);
  }

  .proto-pill.is-on {
    background: color-mix(in srgb, var(--text) 8%, transparent);
    color: var(--text);
    box-shadow: inset 0 0 0 1px color-mix(in srgb, var(--text) 20%, transparent);
  }

  .model-line {
    display: flex;
    align-items: center;
    gap: 12px;
  }

  .model-input,
  .model-line :global(.model-select) {
    flex: 1;
    min-width: 0;
    height: 40px;
    font-size: 13.5px;
  }

  .inline-link {
    flex: none;
    color: var(--text-2);
    font-size: 13px;
    transition: color 140ms var(--ease);
  }

  .inline-link:disabled {
    opacity: 0.4;
  }

  .status-ok {
    color: var(--success);
    font-size: 12.5px;
  }

  @media (hover: hover) and (pointer: fine) {
    .key-eye:hover,
    .proto-pill:hover,
    .inline-link:hover:not(:disabled) {
      color: var(--text);
    }
  }
</style>
