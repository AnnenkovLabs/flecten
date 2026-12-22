<script lang="ts">
  import { t } from "../../lib/i18n.svelte";
  import type { OnboardingStore } from "../../lib/onboarding.svelte";
  import ThemePicker from "../ThemePicker.svelte";

  interface Props {
    store: OnboardingStore;
    showBack?: boolean;
    isLast?: boolean;
    onFinish: () => Promise<void>;
  }

  let { store, showBack = false, isLast = false, onFinish }: Props = $props();

  function proceed(): void {
    if (isLast) void onFinish();
    else store.nextStep();
  }
</script>

<section class="scene">
  <div class="copy">
    <h1 tabindex="-1">{t("Choose a theme")}</h1>
    <p>{t("Themes change layout, spacing, typography, and surfaces. You can switch anytime in Settings.")}</p>
  </div>

  <ThemePicker
    surface="onboarding"
    value={store.selectedTheme}
    onchange={(id, card) => store.selectTheme(id, card)}
  />

  <div class="actions">
    <button
      class="ob-primary"
      type="button"
      disabled={store.saving}
      onclick={proceed}
    >
      {#if isLast}
        {store.saving ? t("Saving…") : t("Start using Flecten")}
      {:else}
        {t("Continue")}
      {/if}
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
    gap: 28px;
  }

  .copy {
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  h1 {
    font-size: clamp(30px, 3.8vw, 42px);
    font-weight: 500;
    letter-spacing: -0.04em;
    line-height: 1.08;
    background: linear-gradient(125deg, #ffffff 20%, #dfd8f4 68%, rgba(244, 243, 239, 0.74) 100%);
    -webkit-background-clip: text;
    background-clip: text;
    color: transparent;
  }

  .copy p {
    color: rgba(244, 243, 239, 0.6);
    font-size: 15px;
    line-height: 1.55;
  }

  .actions {
    display: flex;
    align-items: center;
    gap: 22px;
    margin-top: 2px;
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
      gap: 18px;
    }

    h1 {
      font-size: 30px;
    }
  }
</style>
