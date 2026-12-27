<script lang="ts">
  import { onDestroy, onMount, tick } from "svelte";
  import { t } from "../lib/i18n.svelte";
  import { overlayPresence } from "../lib/overlay-presence";
  import { toast } from "../lib/toast.svelte";
  import Icon from "./Icon.svelte";

  let { workspace = false }: { workspace?: boolean } = $props();

  const pointer = Symbol();
  const focus = Symbol();
  const modal = Symbol();
  let obscured = $state(false);
  let stack: HTMLDivElement | undefined = $state();

  $effect(() => {
    toast.items;
    void tick().then(() => {
      if (!stack?.isConnected) return;
      toast.hold(pointer, stack.matches(":hover"));
      toast.hold(focus, stack.contains(document.activeElement));
    });
  });

  onMount(() => {
    let mounted = true;
    const sync = () => {
      if (!mounted) return;
      obscured = document.querySelector("dialog:modal") !== null;
      toast.hold(modal, obscured);
    };
    const toggle = (event: Event) => {
      if (event.target instanceof HTMLDialogElement) queueMicrotask(sync);
    };
    document.addEventListener("beforetoggle", toggle, true);
    sync();
    return () => {
      mounted = false;
      document.removeEventListener("beforetoggle", toggle, true);
      toast.hold(modal, false);
    };
  });

  onDestroy(() => {
    toast.hold(pointer, false);
    toast.hold(focus, false);
  });
</script>

<!-- Sits on top of the dock it is placed in, so it never covers the composer or the run strip. -->
<div
  class="toasts"
  class:is-workspace={workspace}
  role="group"
  hidden={obscured}
  bind:this={stack}
  onpointerenter={() => toast.hold(pointer, true)}
  onpointerleave={() => toast.hold(pointer, false)}
  onfocusin={() => toast.hold(focus, true)}
  onfocusout={(event) => {
    if (!(event.relatedTarget instanceof Node) || !event.currentTarget.contains(event.relatedTarget)) {
      toast.hold(focus, false);
    }
  }}
>
  {#each toast.items as item (item.id)}
    <div
      class="toast inline-popover"
      class:is-error={item.tone === "error"}
      role="group"
      transition:overlayPresence
    >
      <span class="toast-text" role={item.tone === "error" ? "alert" : "status"}>{item.text}</span>
      {#if item.action}
        <button
          class="toast-action"
          type="button"
          onclick={() => {
            toast.dismiss(item.id);
            item.action?.run();
          }}
        >
          {item.action.label}
        </button>
      {/if}
      <button
        class="toast-dismiss"
        type="button"
        aria-label={t("Dismiss notification")}
        data-tooltip={t("Hide")}
        onclick={() => toast.dismiss(item.id)}
      >
        <Icon name="x" size={13} />
      </button>
    </div>
  {/each}
</div>

<style>
  .toasts {
    position: absolute;
    left: 50%;
    bottom: calc(100% + 10px);
    z-index: 20;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 6px;
    width: min(calc(100% - 24px), 460px);
    transform: translateX(-50%);
    pointer-events: none;
  }

  .toasts.is-workspace { bottom: 12px; z-index: 15; }
  .toasts[hidden] { display: none; }

  .toast {
    --overlay-offset: 0 4px;
    display: flex;
    align-items: center;
    gap: 6px;
    max-width: 100%;
    padding: 4px 5px 4px 12px;
    border-radius: calc(11px * var(--round));
    background: var(--raised);
    box-shadow:
      0 0 0 1px rgba(255, 255, 255, 0.08),
      0 8px 24px rgba(0, 0, 0, 0.35),
      inset 0 1px 0 rgba(255, 255, 255, 0.06);
    color: var(--text-2);
    font-size: 12.5px;
    line-height: 1.4;
    pointer-events: auto;
  }

  .toast.is-error {
    box-shadow:
      0 0 0 1px rgba(226, 162, 162, 0.32),
      0 8px 24px rgba(0, 0, 0, 0.35),
      inset 0 1px 0 rgba(255, 255, 255, 0.06);
    color: var(--text);
  }

  .toast.is-error::before {
    content: "";
    flex: none;
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: var(--error);
  }

  .toast-text {
    min-width: 0;
    overflow-wrap: anywhere;
    text-wrap: pretty;
  }

  .toast-action {
    flex: none;
    min-height: 28px;
    padding: 0 8px;
    border-radius: calc(6px * var(--round));
    color: var(--text);
    font-size: 12.5px;
    font-weight: 600;
    text-decoration: underline;
    text-underline-offset: 3px;
  }

  .toast-action:hover { background: color-mix(in srgb, var(--text) 8%, transparent); }

  .toast-action:focus-visible {
    outline: 2px solid var(--primary);
    outline-offset: 1px;
  }

  .toast-dismiss {
    position: relative;
    display: grid;
    flex: none;
    place-items: center;
    width: 28px;
    height: 28px;
    padding: 0;
    border: 0;
    border-radius: calc(6px * var(--round));
    background: transparent;
    color: var(--muted);
    cursor: pointer;
    transition:
      background-color var(--t-touch) var(--ease),
      color var(--t-touch) var(--ease);
  }

  .toast-dismiss:hover {
    background: color-mix(in srgb, var(--text) 8%, transparent);
    color: var(--text);
  }

  @media (pointer: coarse) {
    .toast-action { min-height: 44px; }
    .toast-dismiss { width: 44px; height: 44px; }
  }

  .toast-dismiss:focus-visible {
    outline: 2px solid var(--primary);
    outline-offset: 1px;
  }
</style>
