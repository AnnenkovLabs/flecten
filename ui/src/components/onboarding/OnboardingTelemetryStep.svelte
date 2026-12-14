<script lang="ts">
  import { expandable } from "../../lib/motion";
  import { t } from "../../lib/i18n.svelte";
  import type { OnboardingStore } from "../../lib/onboarding.svelte";
  import Icon from "../Icon.svelte";

  interface Props {
    store: OnboardingStore;
    showBack?: boolean;
    onFinish: () => Promise<void>;
  }

  let { store, showBack = true, onFinish }: Props = $props();

  const customState = $derived(
    !store.telemetryEnabled
      ? t("Off")
      : store.telemetryDiagnostics && store.telemetryUsage
        ? ""
        : store.telemetryDiagnostics
          ? t("Stability only")
          : t("Features only"),
  );
</script>

<section class="scene">
  <div class="copy">
    <h1 tabindex="-1">{t("Help make Flecten better")}</h1>
    <p>{t("Anonymous metrics help us fix crashes fast and focus on what you use. Never your code, prompts, paths, or keys.")}</p>
  </div>

  <div class="controls">
    <label class="toggle-row toggle-row--main">
      <span class="toggle-text">
        <strong>{t("Share anonymous telemetry")}</strong>
        <span>{t("Random anonymous ID · EU server")}</span>
      </span>
      <input
        class="sr-only"
        type="checkbox"
        checked={store.telemetryEnabled}
        onchange={(event) => store.setTelemetryMaster(event.currentTarget.checked)}
      />
      <span class="ob-toggle" aria-hidden="true"></span>
    </label>

    <div class="sub-section">
      <button
        class="customize-link"
        type="button"
        aria-expanded={store.telemetryCustomOpen}
        onclick={() => { store.telemetryCustomOpen = !store.telemetryCustomOpen; }}
      >
        <span>{t("Choose individually")}</span>
        {#if customState}
          <span class="customize-state">{customState}</span>
        {/if}
        <span class="customize-caret" class:is-open={store.telemetryCustomOpen} aria-hidden="true">
          <Icon name="chevron-down" size={13} />
        </span>
      </button>

      <div class="sub-list" use:expandable={store.telemetryCustomOpen} inert={!store.telemetryCustomOpen}>
          <label class="toggle-row">
            <span class="toggle-text">
              <strong>{t("Errors and stability")}</strong>
              <span>{t("Crash codes, provider retries, and startup speed")}</span>
            </span>
            <input
              class="sr-only"
              type="checkbox"
              checked={store.telemetryDiagnostics}
              onchange={(event) => store.setTelemetryCategory("diagnostics", event.currentTarget.checked)}
            />
            <span class="ob-toggle" aria-hidden="true"></span>
          </label>

          <label class="toggle-row">
            <span class="toggle-text">
              <strong>{t("Feature usage")}</strong>
              <span>{t("Views, modes, and built-in tools used")}</span>
            </span>
            <input
              class="sr-only"
              type="checkbox"
              checked={store.telemetryUsage}
              onchange={(event) => store.setTelemetryCategory("usage", event.currentTarget.checked)}
            />
            <span class="ob-toggle" aria-hidden="true"></span>
          </label>
      </div>
    </div>
  </div>

  <div class="actions">
    <button
      class="ob-primary"
      type="button"
      disabled={store.saving}
      onclick={() => void onFinish()}
    >
      {store.saving ? t("Saving…") : t("Start using Flecten")}
    </button>
    {#if showBack}
      <button
        class="ob-ghost"
        type="button"
        disabled={store.saving}
        onclick={() => store.prevStep()}
      >
        {t("Back")}
      </button>
    {/if}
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
    color: rgba(244, 243, 239, 0.62);
    font-size: 15.5px;
    line-height: 1.6;
  }

  .controls {
    display: flex;
    flex-direction: column;
    gap: 18px;
  }

  .toggle-row {
    position: relative;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 24px;
    padding: 12px 0;
    cursor: pointer;
  }

  .toggle-row--main {
    padding: 18px 0;
    border-top: 1px solid rgba(244, 243, 239, 0.08);
    border-bottom: 1px solid rgba(244, 243, 239, 0.08);
  }

  .toggle-text {
    display: flex;
    flex-direction: column;
    gap: 3px;
    min-width: 0;
  }

  .toggle-text strong {
    color: #f4f3ef;
    font-size: 14.5px;
    font-weight: 500;
    letter-spacing: -0.01em;
  }

  .toggle-text span {
    color: rgba(244, 243, 239, 0.64);
    font-size: 13px;
    line-height: 1.45;
  }

  .sub-section {
    display: flex;
    flex-direction: column;
    gap: 12px;
  }

  .customize-link {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    width: fit-content;
    min-height: var(--control-h);
    padding: 2px 0;
    color: rgba(244, 243, 239, 0.64);
    font-size: 12.5px;
    font-weight: 500;
    letter-spacing: 0.01em;
    transition: color 140ms var(--ease);
  }

  .customize-state {
    color: var(--primary);
  }

  .customize-caret {
    display: inline-flex;
    opacity: 0.7;
    transition: rotate var(--t-touch) var(--ease);
  }

  .customize-caret.is-open {
    rotate: 180deg;
  }

  .sub-list {
    position: relative;
    display: flex;
    flex-direction: column;
    gap: 2px;
    padding-left: 18px;
  }

  .sub-list::before {
    content: "";
    position: absolute;
    top: 8px;
    bottom: 8px;
    left: 0;
    width: 1px;
    background: linear-gradient(
      180deg,
      rgba(183, 161, 232, 0.48),
      rgba(244, 243, 239, 0.08)
    );
  }

  .sub-list .toggle-row {
    padding: 9px 0;
  }

  .sub-list .toggle-text strong {
    font-size: 14px;
    color: rgba(244, 243, 239, 0.88);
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
    opacity: 0.55;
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
    .customize-link:hover,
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

    .toggle-row--main {
      padding: 13px 0;
    }

    .sub-list .toggle-row {
      padding: 7px 0;
    }
  }
</style>
