<script lang="ts">
  import { onMount } from "svelte";
  import { locales } from "../../lib/i18n/locales";
  import { i18n, setLocale, t } from "../../lib/i18n.svelte";
  import { settingsSection } from "../../lib/motion";
  import { modal } from "../../lib/modal";
  import { overlayPresence } from "../../lib/overlay-presence";
  import { OnboardingStore } from "../../lib/onboarding.svelte";
  import Select from "../controls/Select.svelte";
  import Icon from "../Icon.svelte";
  import OnboardingProviderStep from "./OnboardingProviderStep.svelte";
  import OnboardingThemeStep from "./OnboardingThemeStep.svelte";
  import OnboardingTelemetryStep from "./OnboardingTelemetryStep.svelte";
  import type { OnboardingStepId } from "../../../../shared/onboarding";

  interface Props {
    dismissible?: boolean;
    onClose?: () => void;
    onComplete: () => void;
  }

  let { dismissible = false, onClose, onComplete }: Props = $props();
  const store = new OnboardingStore();
  let dialogEl = $state<HTMLDialogElement | null>(null);
  const localeOptions = locales.map((entry) => ({
    value: entry.id,
    label: entry.name,
    lang: entry.id,
  }));

  function stepLabel(step: OnboardingStepId): string {
    if (step === "provider") return t("API");
    if (step === "theme") return t("Themes");
    return t("Telemetry");
  }

  function closeModal(): void {
    if (!dismissible || store.saving) return;
    store.revertTheme();
    onClose?.();
  }

  let center: HTMLElement;
  $effect(() => {
    if (store.loading) return;
    void store.step;
    // The previous step's button is removed. Keep keyboard and reading order together.
    center.scrollTop = 0;
    center.querySelector("h1")?.focus({ preventScroll: true });
  });

  onMount(() => {
    void store.load({ forceFull: dismissible });
  });

  async function submitFinish(): Promise<void> {
    const saved = await store.finish();
    if (saved) onComplete();
  }
</script>

<dialog
  class="onboarding"
  bind:this={dialogEl}
  use:modal={() => dialogEl}
  transition:overlayPresence|global
  closedby={dismissible ? "closerequest" : "none"}
  tabindex="-1"
  aria-label={t("Welcome to Flecten")}
  oncancel={(event) => { event.preventDefault(); closeModal(); }}
>
  <div class="ob-stage">
    <div class="ob-rails" aria-hidden="true"></div>
    <div class="ob-horizon" aria-hidden="true"></div>

    <header class="ob-chrome">
      <span class="ob-brand">
        <Icon name="mark" size={16} />
        <span translate="no">Flecten</span>
      </span>

      {#if store.hasMultipleSteps}
        <span class="ob-index" aria-hidden="true">
          {String(store.stepIndex + 1).padStart(2, "0")} <span>/ {String(store.steps.length).padStart(2, "0")}</span>
        </span>
      {:else}
        <span></span>
      {/if}

      <div class="ob-chrome-right">
        <div class="ob-locale">
          <Select
            class="ob-locale-select"
            aria-label={t("Interface language")}
            value={i18n.locale}
            options={localeOptions}
            onchange={(next) => setLocale(next)}
          />
        </div>
        {#if dismissible}
          <button
            class="ob-close"
            type="button"
            aria-label={t("Close")}
            disabled={store.saving}
            onclick={closeModal}
          >
            <Icon name="x" size={16} />
          </button>
        {/if}
      </div>
    </header>

    <main class="ob-center" bind:this={center}>
      <div class="ob-column" class:is-wide={store.step === "theme"} use:settingsSection={store.step}>
        {#if store.loading}
          <p class="ob-loading" role="status">{t("Preparing setup…")}</p>
        {:else if store.step === "provider"}
          <OnboardingProviderStep {store} isLast={store.isLastStep} onFinish={submitFinish} />
        {:else if store.step === "theme"}
          <OnboardingThemeStep
            {store}
            showBack={store.canGoBack}
            isLast={store.isLastStep}
            onFinish={submitFinish}
          />
        {:else}
          <OnboardingTelemetryStep {store} showBack={store.canGoBack} onFinish={submitFinish} />
        {/if}

        {#if store.error}
          <p class="ob-error" role="alert">{store.error}</p>
        {/if}
      </div>
    </main>

    {#if store.hasMultipleSteps}
      <footer class="ob-progress" aria-label={t("Setup progress")}>
        {#each store.steps as entry, index (entry)}
          {#if index < store.stepIndex}
            <button
              class="ob-dash"
              type="button"
              aria-label={stepLabel(entry)}
              disabled={store.saving}
              onclick={() => store.goToStep(entry)}
            ></button>
          {:else}
            <span
              class="ob-dash"
              class:is-on={store.step === entry}
              aria-current={store.step === entry ? "step" : undefined}
              role="img" aria-label={stepLabel(entry)}
            ></span>
          {/if}
        {/each}
      </footer>
    {:else}
      <div class="ob-progress-spacer" aria-hidden="true"></div>
    {/if}
  </div>
</dialog>

<style>
  .onboarding {
    position: fixed;
    inset: 0;
    width: 100vw;
    height: 100dvh;
    max-width: none;
    max-height: none;
    margin: 0;
    padding: 0;
    border: 0;
    background:
      radial-gradient(ellipse 62% 44% at 50% -4%, rgba(183, 161, 232, 0.11), transparent 70%),
      radial-gradient(ellipse 84% 58% at 50% 38%, #131317 0%, #09090b 64%, #050507 100%);
    color: var(--text);
    overscroll-behavior: contain;
  }

  .onboarding::backdrop {
    background: #050507;
  }

  .onboarding[open] {
    display: flex;
  }

  .ob-stage {
    position: relative;
    display: grid;
    grid-template-rows: auto minmax(0, 1fr) auto;
    width: 100%;
    height: 100%;
    padding: 28px clamp(24px, 4.5vw, 56px);
    overflow-y: auto;
  }

  /* Subtle cinema architectural rails framing the full viewport. */
  .ob-rails {
    position: fixed;
    inset: 0 clamp(24px, 4.5vw, 56px);
    border-left: 1px solid rgba(244, 243, 239, 0.045);
    border-right: 1px solid rgba(244, 243, 239, 0.045);
    pointer-events: none;
  }

  .ob-horizon {
    position: fixed;
    top: 0;
    left: 20%;
    right: 20%;
    height: 1px;
    background: linear-gradient(
      90deg,
      transparent,
      rgba(183, 161, 232, 0.42) 50%,
      transparent
    );
    pointer-events: none;
  }

  .ob-chrome {
    position: relative;
    z-index: 2;
    display: grid;
    grid-template-columns: 1fr auto 1fr;
    align-items: center;
    gap: 16px;
    padding-inline: clamp(12px, 2vw, 24px);
  }

  .ob-brand {
    display: inline-flex;
    align-items: center;
    gap: 9px;
    color: var(--primary);
    font-size: 14px;
    font-weight: 600;
    letter-spacing: -0.02em;
  }

  .ob-brand span {
    color: rgba(244, 243, 239, 0.86);
  }

  .ob-index {
    font-family: var(--mono);
    font-size: 11.5px;
    letter-spacing: 0.14em;
    color: rgba(244, 243, 239, 0.72);
    font-variant-numeric: tabular-nums;
    user-select: none;
  }

  .ob-index span {
    color: rgba(244, 243, 239, 0.62);
  }

  .ob-chrome-right {
    display: inline-flex;
    align-items: center;
    justify-self: end;
    gap: 8px;
  }

  .ob-locale :global(.ob-locale-select) {
    height: 30px;
    min-width: 96px;
    padding: 0 10px;
    border-radius: 999px;
    background: rgba(255, 255, 255, 0.025);
    color: rgba(244, 243, 239, 0.56);
    font-size: 12.5px;
    box-shadow: inset 0 0 0 1px rgba(244, 243, 239, 0.07);
    transition:
      color 140ms var(--ease),
      box-shadow 140ms var(--ease);
  }

  .ob-close {
    display: grid;
    place-items: center;
    width: 30px;
    height: 30px;
    border-radius: 999px;
    color: rgba(244, 243, 239, 0.52);
    transition:
      color 140ms var(--ease),
      background 140ms var(--ease);
  }

  .ob-center {
    position: relative;
    z-index: 2;
    display: grid;
    place-items: safe center;
    min-height: 0;
    padding: 20px 8px clamp(24px, 3vh, 36px);
    overflow-y: auto;
    overscroll-behavior: contain;
  }

  .ob-column {
    width: min(100%, 490px);
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 16px;
  }

  .ob-column :global(.scene h1) { text-wrap: balance; }
  .ob-column :global(.scene p) { text-wrap: pretty; overflow-wrap: anywhere; }
  .ob-column :global(.scene .actions) { flex-wrap: wrap; row-gap: 6px; }
  .ob-column :global(.scene [role="radio"][aria-checked="true"]) { font-weight: 600; }
  .ob-column :global(.scene input:focus-visible),
  .ob-column :global(.scene button:focus-visible) {
    outline: 2px solid var(--primary);
    outline-offset: 2px;
  }

  .ob-column.is-wide {
    width: min(100%, 840px);
  }

  .ob-loading {
    color: var(--muted);
    font-size: 14px;
  }

  .ob-error {
    color: var(--error);
    font-size: 13px;
    line-height: 1.5;
  }

  .ob-progress {
    position: relative;
    z-index: 2;
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 10px;
    padding-top: 4px;
  }

  .ob-dash {
    display: grid;
    place-items: center;
    width: var(--control-h);
    height: var(--control-h);
    border-radius: calc(6px * var(--round));
  }

  .ob-dash::before {
    content: "";
    width: 28px;
    height: 2px;
    border-radius: 2px;
    background: rgba(244, 243, 239, 0.14);
    transition: background 180ms var(--ease);
  }

  button.ob-dash::before { background: rgba(244, 243, 239, 0.56); }
  button.ob-dash:is(:hover, :focus-visible)::before { background: var(--text); }

  .ob-dash.is-on::before {
    background: var(--primary);
    box-shadow: 0 0 12px rgba(183, 161, 232, 0.45);
  }

  /* Refined, calm precision switches inside onboarding. */
  .onboarding :global(.ob-toggle) {
    position: relative;
    display: inline-flex;
    align-items: center;
    width: 38px;
    height: 21px;
    flex: none;
    border-radius: 999px;
    background: rgba(244, 243, 239, 0.11);
    box-shadow: inset 0 0 0 1px rgba(244, 243, 239, 0.08);
    transition:
      background 150ms var(--ease),
      box-shadow 150ms var(--ease);
  }

  .onboarding :global(.ob-toggle::after) {
    content: "";
    position: absolute;
    top: 3px;
    left: 3px;
    width: 15px;
    height: 15px;
    border-radius: 50%;
    background: rgba(244, 243, 239, 0.62);
    box-shadow: 0 1px 3px rgba(0, 0, 0, 0.45);
    transition:
      transform 150ms var(--ease),
      background 150ms var(--ease);
  }

  .onboarding :global(input:checked + .ob-toggle) {
    background: linear-gradient(135deg, #c6b2f2, #9e86d4);
    box-shadow:
      inset 0 1px 0 rgba(255, 255, 255, 0.32),
      0 0 14px rgba(183, 161, 232, 0.22);
  }

  .onboarding :global(input:checked + .ob-toggle::after) {
    transform: translateX(17px);
    background: #14101c;
  }

  .onboarding :global(input:focus-visible + .ob-toggle) {
    outline: 2px solid var(--primary);
    outline-offset: 3px;
  }

  @media (hover: hover) and (pointer: fine) {
    .ob-locale :global(.ob-locale-select:hover) {
      color: var(--text);
      box-shadow: inset 0 0 0 1px rgba(244, 243, 239, 0.16);
    }

    .ob-close:hover {
      background: rgba(255, 255, 255, 0.06);
      color: var(--text);
    }
  }

  @media (forced-colors: active) {
    .ob-column :global(.scene h1) { color: CanvasText; }
    .ob-column :global(.scene [role="radio"][aria-checked="true"]) { outline: 2px solid Highlight; }
  }

  @media (max-height: 700px) {
    .ob-stage {
      padding: 18px clamp(20px, 4vw, 44px);
    }

    .ob-center {
      padding: 8px;
    }
  }

  @media (max-width: 640px) {
    .ob-rails {
      display: none;
    }

    .ob-chrome {
      grid-template-columns: auto 1fr;
      padding-inline: 0;
    }

    .ob-index {
      display: none;
    }
  }
</style>
