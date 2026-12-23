<script lang="ts">
  import { t } from "../lib/i18n.svelte";
  import { serviceRecovery as recovery } from "../lib/run/service-recovery.svelte";
  import { sendAgent } from "../lib/desktop";
  import Icon from "./Icon.svelte";
  import { overlayPresence } from "../lib/overlay-presence";

  function retry(): void {
    recovery.lost();
    if (!sendAgent({ type: "hello" })) recovery.failed();
  }

  const offline = $derived(recovery.disconnected && !recovery.active);
  const restored = $derived(recovery.phase === "restored");
  function show(element: HTMLDivElement) {
    element.showPopover();
  }
</script>

{#if recovery.phase !== "idle" || offline}
  <div class="service-recovery" popover="manual" use:show transition:overlayPresence|global>
    {#if offline}
      <strong role="status">{recovery.problem}</strong>
      <button type="button" class="st-btn st-btn--quiet st-btn--sm" onclick={retry}>{t("Retry")}</button>
    {:else}
    <span class="symbol" class:restored aria-hidden="true">
      <Icon name={restored ? "check" : "refresh"} size={18} />
    </span>
    <div role="status" aria-live="polite" aria-atomic="true">
      <strong>{restored ? t("Back online") : recovery.phase === "restarting" ? t("Restarting service…") : t("Reconnecting…")}</strong>
      {#if !restored}
        <p>{t("This window stays open. Interrupted tasks resume when it’s safe.")}</p>
      {/if}
    </div>
    {/if}
  </div>
{/if}

<style>
  .service-recovery {
    position: fixed;
    inset: 48px auto auto 50%;
    transform: translateX(-50%);
    margin: 0;
    width: fit-content;
    max-width: min(400px, calc(100vw - 48px));
    padding: 12px 16px;
    border: 1px solid var(--line-strong);
    border-radius: calc(14px * var(--round));
    background: var(--raised);
    box-shadow: 0 8px 24px rgba(0, 0, 0, 0.28);
    color: var(--text);
    font-size: 13px;
    line-height: 1.45;
    pointer-events: none;
  }

  .service-recovery:popover-open {
    display: flex;
    align-items: center;
    gap: 12px;
  }

  button { pointer-events: auto; }

  .symbol {
    display: flex;
    color: var(--primary);
  }

  .symbol.restored { color: var(--success); }
  p { margin: 2px 0 0; color: var(--text-2); }

  @media (prefers-reduced-motion: no-preference) {
    .symbol:not(.restored) { animation: service-turn 1.3s linear infinite; }
  }

  @keyframes service-turn {
    to { transform: rotate(360deg); }
  }
</style>
