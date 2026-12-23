<script lang="ts">
  import { untrack } from "svelte";
  import { CHATGPT_PROVIDER_ID } from "../../../../shared/chatgpt";
  import { chatgpt } from "../../lib/chatgpt.svelte";
  import { radioKeydown } from "../../lib/settings/navigation";
  import { t } from "../../lib/i18n.svelte";
  import { FEATURED_PROVIDERS } from "../../lib/onboarding-providers";
  import type { OnboardingStore } from "../../lib/onboarding.svelte";
  import { apiKeyPrivacy } from "../../lib/twin/privacy.svelte";
  import ChatGptSignIn from "../ChatGptSignIn.svelte";
  import Select from "../controls/Select.svelte";
  import Icon from "../Icon.svelte";
  import ProviderGlyph from "../ProviderGlyph.svelte";
  import OnboardingCustomProvider from "./OnboardingCustomProvider.svelte";

  interface Props {
    store: OnboardingStore;
    isLast?: boolean;
    onFinish?: () => Promise<void>;
  }

  let { store, isLast = false, onFinish }: Props = $props();
  let showKey = $state(false);
  const activeMeta = $derived(store.activeProviderMeta);
  const existingKeySource = $derived(store.providerKeySource(activeMeta.id));
  const account = $derived(chatgpt.active);
  // ChatGPT joins the choices once an account is signed in.
  const signedInPill = $derived(account ? store.config?.providers[CHATGPT_PROVIDER_ID] : undefined);
  const pills = $derived(signedInPill
    ? [{ id: CHATGPT_PROVIDER_ID, name: "ChatGPT", baseUrl: signedInPill.baseUrl }, ...FEATURED_PROVIDERS]
    : FEATURED_PROVIDERS);

  // A sign-in from before this step is already part of the loaded settings.
  const before = untrack(() => chatgpt.signedIn);
  $effect(() => {
    const fresh = chatgpt.signedIn;
    if (fresh && fresh !== before) untrack(() => void store.adoptSignIn(fresh));
  });

  function proceed(skip: boolean): void {
    if (isLast && onFinish) {
      store.skippedProvider = skip;
      void onFinish();
      return;
    }
    store.nextStep(skip);
  }
</script>

<section class="scene">
  <div class="copy">
    <h1 tabindex="-1">{t("Connect a model")}</h1>
    <p>{t("Your key stays on this device.")}</p>
  </div>

  <div class="providers" role="radiogroup" aria-label={t("Choose a provider")}>
    {#each pills as provider (provider.id)}
      {@const selected = store.mode === "catalog" && store.selectedProvider === provider.id}
      <button
        class="provider-pill"
        class:is-on={selected}
        type="button"
        role="radio"
        tabindex={selected ? 0 : -1}
        onkeydown={radioKeydown}
        aria-checked={selected}
        onclick={() => { showKey = false; store.mode = "catalog"; void store.selectProvider(provider.id); }}
      >
        <ProviderGlyph id={provider.id} baseUrl={provider.baseUrl} title={provider.name} size={18} />
        <span>{provider.name}</span>
      </button>
    {/each}
    <button
      class="provider-pill"
      class:is-on={store.mode === "custom"}
      type="button"
      role="radio"
      tabindex={store.mode === "custom" ? 0 : -1}
      onkeydown={radioKeydown}
      aria-checked={store.mode === "custom"}
      onclick={() => { showKey = false; store.mode = "custom"; store.error = ""; }}
    >
      <Icon name="server" size={14} />
      <span>{t("Custom API")}</span>
    </button>
  </div>

  {#if store.mode === "catalog"}
    <div class="fields">
      {#if !signedInPill}
        <ChatGptSignIn variant="row" compact />
      {/if}
      {#if activeMeta.signIn}
        {#if account}<p class="quiet-ok">{t("Signed in as {0}", [account.email])}</p>{/if}
      {:else if !activeMeta.local}
        <div class="key-wrap" use:apiKeyPrivacy={showKey}>
          <span class="key-label">{t("API key")}</span>
          <input
            class="ob-input key-input"
            aria-label={t("API key")}
            type={showKey ? "text" : "password"}
            bind:value={store.apiKey}
            placeholder={existingKeySource !== "none" ? t("Keep detected key") : activeMeta.keyPlaceholder}
            autocomplete="off"
            spellcheck="false"
          />
          <button
            class="key-eye"
            type="button"
            aria-label={showKey ? t("Hide API key") : t("Show API key")}
            onclick={() => { showKey = !showKey; }}
          >
            <Icon name={showKey ? "eye-off" : "eye"} size={15} />
          </button>
        </div>
        {#if existingKeySource === "env" && activeMeta.apiKeyEnv}
          <p class="quiet-ok">{t("Detected from {0}", [activeMeta.apiKeyEnv])}</p>
        {:else if existingKeySource === "stored"}
          <p class="quiet-ok">{t("Key saved")}</p>
        {/if}
      {:else}
        <p class="quiet-ok">{t("{0} runs locally. No API key needed.", [activeMeta.name])}</p>
      {/if}

      <div class="meta-row">
        {#if store.activeModels.length > 0}
          <Select
            class="model-select"
            aria-label={t("Default model")}
            bind:value={store.selectedModel}
            options={store.activeModels}
            disabled={store.loadingModels}
            placeholder={t("Select a model")}
          />
        {:else}
          <input
            class="model-inline"
            aria-label={t("Default model")}
            bind:value={store.selectedModel}
            placeholder={store.loadingModels ? t("Loading models…") : t("Model ID")}
            spellcheck="false"
          />
        {/if}

        {#if !activeMeta.signIn}
          <button
            class="quiet-action"
            type="button"
            disabled={!store.canTestProvider}
            onclick={() => void store.testConnection()}
          >
            {store.testing ? t("Checking…") : t("Check connection")}
          </button>
        {/if}
      </div>

      {#if store.testResult}
        <p class="probe" class:is-ok={store.testResult.ok} class:is-err={!store.testResult.ok} role="status">
          {store.testResult.ok
            ? t("Connected ({0} ms)", [store.testResult.latencyMs])
            : store.testResult.message}
        </p>
      {/if}
    </div>
  {:else}
    <OnboardingCustomProvider {store} />
  {/if}

  <div class="actions">
    <button
      class="ob-primary"
      type="button"
      disabled={!store.canContinueProvider || store.saving}
      onclick={() => proceed(false)}
    >
      {isLast ? (store.saving ? t("Saving…") : t("Start using Flecten")) : t("Continue")}
    </button>
    <button
      class="ob-ghost"
      type="button"
      disabled={store.loading || store.custom.discovering || store.saving}
      onclick={() => proceed(true)}
    >
      {t("Later")}
    </button>
  </div>
</section>

<style>
  .scene {
    display: flex;
    flex-direction: column;
    gap: 30px;
  }

  .copy {
    display: flex;
    flex-direction: column;
    gap: 12px;
  }

  h1 {
    font-size: clamp(32px, 4.1vw, 44px);
    font-weight: 500;
    letter-spacing: -0.04em;
    line-height: 1.08;
    background: linear-gradient(125deg, #ffffff 20%, #dfd8f4 68%, rgba(244, 243, 239, 0.74) 100%);
    -webkit-background-clip: text;
    background-clip: text;
    color: transparent;
  }

  .copy p {
    color: rgba(244, 243, 239, 0.56);
    font-size: 15.5px;
    line-height: 1.55;
  }

  .providers {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }

  .provider-pill {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    height: 36px;
    padding: 0 13px 0 9px;
    border-radius: 999px;
    background: rgba(255, 255, 255, 0.028);
    color: rgba(244, 243, 239, 0.7);
    font-size: 13px;
    font-weight: 500;
    box-shadow: inset 0 0 0 1px rgba(244, 243, 239, 0.08);
    transition:
      background 140ms var(--ease),
      color 140ms var(--ease),
      box-shadow 140ms var(--ease);
  }

  .provider-pill.is-on {
    background: rgba(183, 161, 232, 0.12);
    color: #f4f3ef;
    box-shadow:
      inset 0 0 0 1px rgba(183, 161, 232, 0.54),
      inset 0 1px 0 rgba(255, 255, 255, 0.14);
  }

  .fields {
    display: flex;
    flex-direction: column;
    gap: 14px;
  }

  .key-wrap {
    position: relative;
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 6px;
  }

  .key-label {
    color: var(--text-2);
    font-size: 13px;
  }

  .ob-input {
    width: 100%;
    height: 48px;
    padding: 0 44px 0 16px;
    border: 0;
    border-radius: calc(12px * var(--round));
    outline: 0;
    background: rgba(255, 255, 255, 0.032);
    color: var(--text);
    font-size: 14px;
    box-shadow:
      inset 0 0 0 1px rgba(244, 243, 239, 0.1),
      inset 0 1px 0 rgba(255, 255, 255, 0.04);
    transition:
      box-shadow 140ms var(--ease),
      background 140ms var(--ease);
  }

  .ob-input::placeholder {
    color: rgba(244, 243, 239, 0.56);
  }

  .ob-input:focus {
    background: rgba(255, 255, 255, 0.045);
    box-shadow:
      inset 0 0 0 1px rgba(183, 161, 232, 0.68),
      0 0 0 4px rgba(183, 161, 232, 0.08);
  }

  .key-eye {
    position: absolute;
    right: 7px;
    bottom: 7px;
    display: grid;
    place-items: center;
    width: 34px;
    height: 34px;
    color: rgba(244, 243, 239, 0.45);
    transition: color 140ms var(--ease);
  }

  .quiet-ok {
    color: var(--success);
    font-size: 13px;
  }

  .meta-row {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
  }

  .meta-row :global(.model-select),
  .model-inline {
    min-width: 0;
    max-width: 290px;
    height: 34px;
    padding: 0 12px;
    border: 0;
    border-radius: 999px;
    outline: 0;
    background: rgba(255, 255, 255, 0.022);
    color: rgba(244, 243, 239, 0.72);
    font-size: 13px;
    box-shadow: inset 0 0 0 1px rgba(244, 243, 239, 0.08);
  }

  .quiet-action {
    flex: none;
    min-height: var(--control-h);
    color: rgba(244, 243, 239, 0.7);
    font-size: 13px;
    transition: color 140ms var(--ease);
  }

  .quiet-action:disabled {
    opacity: 0.7;
  }

  .probe {
    font-size: 12.5px;
  }

  .probe.is-ok {
    color: var(--success);
  }

  .probe.is-err {
    color: var(--error);
  }

  .actions {
    display: flex;
    align-items: center;
    gap: 22px;
    margin-top: 6px;
  }

  .ob-primary {
    height: 44px;
    padding: 0 28px;
    border-radius: 999px;
    background: linear-gradient(135deg, #f8f7fb 0%, #ded9ec 100%);
    color: #09090d;
    font-size: 14px;
    font-weight: 600;
    box-shadow:
      inset 0 1px 0 rgba(255, 255, 255, 0.8),
      0 10px 30px rgba(183, 161, 232, 0.18);
    transition:
      opacity 140ms var(--ease),
      box-shadow 160ms var(--ease);
  }

  .ob-primary:disabled {
    background: rgba(244, 243, 239, 0.07);
    color: rgba(244, 243, 239, 0.34);
    box-shadow: inset 0 0 0 1px rgba(244, 243, 239, 0.06);
  }

  .ob-ghost {
    height: 44px;
    padding: 0 4px;
    color: rgba(244, 243, 239, 0.64);
    font-size: 14px;
    font-weight: 500;
    transition: color 140ms var(--ease);
  }

  @media (hover: hover) and (pointer: fine) {
    .provider-pill:hover:not(.is-on) {
      background: rgba(255, 255, 255, 0.06);
      color: var(--text);
    }

    .key-eye:hover,
    .quiet-action:hover:not(:disabled),
    .ob-ghost:hover:not(:disabled) {
      color: var(--text);
    }

    .ob-primary:hover:not(:disabled) {
      box-shadow:
        inset 0 1px 0 rgba(255, 255, 255, 0.9),
        0 14px 36px rgba(183, 161, 232, 0.28);
    }
  }

  @media (max-height: 700px) {
    .scene {
      gap: 20px;
    }

    h1 {
      font-size: 32px;
    }
  }
</style>
