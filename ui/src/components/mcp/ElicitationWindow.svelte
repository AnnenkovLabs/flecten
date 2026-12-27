<script lang="ts">
  import { modal } from "../../lib/modal";
  import { elicitationPlace } from "../../lib/settings/elicitation-place.svelte";
  import { extensions } from "../../lib/settings/extensions.svelte";
  import ElicitationCard from "./ElicitationCard.svelte";

  /** A chat that opens or comes back needs this long to show the card itself. */
  const SETTLE_MS = 200;

  const requests = $derived(extensions.mcp?.elicitation ?? []);
  const id = $derived(requests[0]?.id);
  let shown = $state<"over" | "modal">();

  $effect(() => {
    shown = undefined;
    if (!id) return;
    // Under a modal dialog nothing can be clicked, so the card has to be one as well.
    const covered = document.querySelector("dialog[open]") !== null;
    if (elicitationPlace.docked && !covered) return;
    const timer = setTimeout(() => (shown = covered ? "modal" : "over"), SETTLE_MS);
    return () => clearTimeout(timer);
  });
</script>

{#snippet card()}
  {#key id}
    {#if requests[0]}<ElicitationCard request={requests[0]} total={requests.length} />{/if}
  {/key}
{/snippet}

<!-- The card closes itself on Escape: that cancels the request. -->
{#if shown === "modal"}
  <dialog class="e-window is-modal" use:modal oncancel={(event) => event.preventDefault()}>{@render card()}</dialog>
{:else if shown === "over"}
  <div class="e-window">{@render card()}</div>
{/if}

<style>
  .e-window {
    position: fixed;
    z-index: 60;
    inset: auto 20px 20px auto;
    width: min(420px, calc(100vw - 40px));
    animation: e-window-in 180ms var(--ease) both;
  }

  .e-window.is-modal {
    inset: 0;
    height: fit-content;
    margin: auto;
    padding: 0;
    overflow: visible;
    border: 0;
    background: none;
    color: inherit;
  }

  @keyframes e-window-in {
    from {
      opacity: 0;
      transform: translateY(8px);
    }
  }

  @media (width < 720px) {
    .e-window {
      inset: auto 12px calc(12px + env(safe-area-inset-bottom)) 12px;
      width: auto;
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .e-window {
      animation: none;
    }
  }
</style>
