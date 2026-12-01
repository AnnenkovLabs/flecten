<script lang="ts">
  import type { ErrorCardKind } from "../lib/run-errors";

  let { kind }: { kind: ErrorCardKind } = $props();

  const POSE_OF: Record<ErrorCardKind, string> = {
    billing: "pleading",
    auth: "disabled",
    permission: "angry",
    not_found: "learning",
    content_policy: "idle",
    invalid_request: "learning",
    context_length: "pleading",
    rate_limit: "idle",
    generic: "angry",
  };

  const pose = $derived(POSE_OF[kind]);
</script>

<div class="error-mascot" data-kind={kind} aria-hidden="true">
  <img
    class="mascot-img"
    src={`./twin/${pose}.webp`}
    alt=""
    width="64"
    height="64"
    draggable="false"
  />
  <span class="mascot-prop" data-prop={kind}>
    {#if kind === "billing"}
      <!-- Coins and empty wallet badge -->
      <svg viewBox="0 0 24 24" width="22" height="22" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">
        <circle cx="12" cy="12" r="9" />
        <path d="M12 7v10M14.8 9.4c-.5-.8-1.5-1.2-2.8-1.2-1.6 0-2.7.8-2.7 1.9 0 1.2 1 1.6 2.7 2 1.7.4 2.8.9 2.8 2.1 0 1.2-1.2 2-2.9 2-1.4 0-2.4-.5-3-1.3" />
      </svg>
    {:else if kind === "auth"}
      <!-- Key badge -->
      <svg viewBox="0 0 24 24" width="22" height="22" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">
        <circle cx="8.5" cy="11.5" r="4" />
        <path d="M12.2 11.5H21M17.5 11.5v3.2M20.5 11.5v2.2" />
      </svg>
    {:else if kind === "permission"}
      <!-- Shield lock badge -->
      <svg viewBox="0 0 24 24" width="22" height="22" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">
        <path d="M12 3.5 5 6.5v5.3c0 4.5 3 7.7 7 8.7 4-1 7-4.2 7-8.7V6.5l-7-3Z" />
        <path d="M9.5 12h5" />
      </svg>
    {:else if kind === "not_found"}
      <!-- Magnifying glass badge -->
      <svg viewBox="0 0 24 24" width="22" height="22" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">
        <circle cx="10.5" cy="10.5" r="5.5" />
        <path d="m14.8 14.8 4.7 4.7M10.5 8.2v2.4M10.5 13h.01" />
      </svg>
    {:else if kind === "content_policy"}
      <!-- Eye-off safety badge -->
      <svg viewBox="0 0 24 24" width="22" height="22" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">
        <path d="M3 3l18 18" />
        <path d="M10.6 10.7a2.5 2.5 0 0 0 2.7 2.7" />
        <path d="M9.4 5.3A9.8 9.8 0 0 1 12 5c4.6 0 8.2 3.1 9.5 7-.5 1.5-1.4 2.9-2.5 4M6.2 6.3C4.4 7.7 3.1 9.7 2.5 12c1.3 3.9 4.9 7 9.5 7 1.5 0 2.9-.3 4.2-.9" />
      </svg>
    {:else if kind === "context_length"}
      <!-- Overflowing stacked pages badge -->
      <svg viewBox="0 0 24 24" width="22" height="22" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">
        <path d="m12 3 8.5 4.5L12 12 3.5 7.5 12 3Z" />
        <path d="m3.5 12 8.5 4.5 8.5-4.5" />
        <path d="m3.5 16.5 8.5 4.5 8.5-4.5" />
      </svg>
    {:else if kind === "invalid_request"}
      <!-- Broken request / alert hexagon badge -->
      <svg viewBox="0 0 24 24" width="22" height="22" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">
        <path d="M14.7 6.3a4 4 0 0 0-5.4 5.4l-5.3 5.3a1.5 1.5 0 0 0 2.1 2.1l5.3-5.3a4 4 0 0 0 5.4-5.4l-2.1 2.1-2.1-2.1 2.1-2.1Z" />
      </svg>
    {:else if kind === "rate_limit"}
      <!-- Hourglass / clock badge -->
      <svg viewBox="0 0 24 24" width="22" height="22" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">
        <circle cx="12" cy="12" r="8.5" />
        <path d="M12 7.5V12l3 2" />
      </svg>
    {:else}
      <!-- Generic alert badge -->
      <svg viewBox="0 0 24 24" width="22" height="22" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">
        <circle cx="12" cy="12" r="8.5" />
        <path d="M12 8v4.5M12 15.8h.01" />
      </svg>
    {/if}
  </span>
</div>

<style>
  .error-mascot {
    position: relative;
    flex: none;
    width: 60px;
    height: 60px;
    display: grid;
    place-items: center;
  }

  .mascot-img {
    width: 58px;
    height: 58px;
    object-fit: contain;
    user-select: none;
    pointer-events: none;
    filter: drop-shadow(0 4px 10px rgba(0, 0, 0, 0.28));
  }

  .mascot-prop {
    position: absolute;
    right: -3px;
    bottom: -2px;
    display: grid;
    place-items: center;
    width: 28px;
    height: 28px;
    border-radius: 50%;
    background: var(--raised);
    color: var(--error);
    box-shadow:
      0 0 0 2px var(--bg),
      0 0 0 3px rgba(226, 162, 162, 0.28),
      0 4px 10px rgba(0, 0, 0, 0.35);
  }

  .mascot-prop[data-prop="billing"] {
    color: #e2c275;
    box-shadow:
      0 0 0 2px var(--bg),
      0 0 0 3px rgba(226, 194, 117, 0.34),
      0 4px 10px rgba(0, 0, 0, 0.35);
  }

  .mascot-prop[data-prop="auth"],
  .mascot-prop[data-prop="not_found"],
  .mascot-prop[data-prop="context_length"],
  .mascot-prop[data-prop="rate_limit"] {
    color: var(--warning);
    box-shadow:
      0 0 0 2px var(--bg),
      0 0 0 3px rgba(211, 189, 145, 0.32),
      0 4px 10px rgba(0, 0, 0, 0.35);
  }

  .mascot-prop[data-prop="content_policy"] {
    color: var(--primary);
    box-shadow:
      0 0 0 2px var(--bg),
      0 0 0 3px rgba(183, 161, 232, 0.32),
      0 4px 10px rgba(0, 0, 0, 0.35);
  }
</style>
