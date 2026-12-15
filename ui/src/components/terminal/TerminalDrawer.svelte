<script lang="ts">
  import { onMount, untrack } from "svelte";
  import { t } from "../../lib/i18n.svelte";
  import { readPreference } from "../../lib/preference-storage";
  import {
    clampTerminalDockHeight,
    DEFAULT_TERMINAL_DOCK_HEIGHT,
    maxTerminalDockHeight,
    MIN_TERMINAL_DOCK_HEIGHT,
    TERMINAL_DOCK_HEIGHT_KEY,
  } from "../../lib/terminal/shortcut";
  import type { TerminalStore } from "../../lib/terminal/store.svelte";
  import { isTerminalFocused } from "../../lib/terminal/xterm-config";
  import type { TerminalLine } from "../../lib/types";
  import ResizeHandle from "../ide/ResizeHandle.svelte";
  import type TerminalWorkbenchComponent from "./TerminalWorkbench.svelte";

  let TerminalWorkbench = $state<typeof TerminalWorkbenchComponent | null>(null);

  interface Props {
    store: TerminalStore;
    open: boolean;
    commandLines?: TerminalLine[];
    onClose: () => void;
    onOpenFile?: ((path: string, line?: number, column?: number) => void) | undefined;
  }

  let { store, open, commandLines = [], onClose, onOpenFile }: Props = $props();

  let viewportHeight = $state(940);
  let storedHeight = $state(DEFAULT_TERMINAL_DOCK_HEIGHT);
  let wasOpen = false;
  let returnFocus: HTMLElement | null = null;
  const maxHeight = $derived(maxTerminalDockHeight(viewportHeight));
  const height = $derived(clampTerminalDockHeight(storedHeight, viewportHeight));

  $effect(() => {
    const isOpen = open;
    untrack(() => {
      if (isOpen && !wasOpen) {
        const active = document.activeElement;
        returnFocus = active instanceof HTMLElement && !isTerminalFocused(active) ? active : null;
      } else if (!isOpen && wasOpen) {
        const target = returnFocus;
        returnFocus = null;
        if (target?.isConnected && (!document.activeElement || document.activeElement === document.body || isTerminalFocused(document.activeElement))) {
          requestAnimationFrame(() => {
            if (target.isConnected) target.focus({ preventScroll: true });
          });
        }
      }
      wasOpen = isOpen;
    });
  });

  function updateHeight(next: number): void {
    const clamped = clampTerminalDockHeight(next, viewportHeight);
    storedHeight = clamped;
    if (typeof localStorage === "undefined") return;
    try {
      localStorage.setItem(TERMINAL_DOCK_HEIGHT_KEY, String(clamped));
    } catch {
      /* Optional layout preference storage. */
    }
  }

  onMount(() => {
    viewportHeight = window.innerHeight;
    if (typeof localStorage !== "undefined") {
      const saved = Number(readPreference(TERMINAL_DOCK_HEIGHT_KEY, ""));
      if (Number.isFinite(saved) && saved > 0) {
        storedHeight = clampTerminalDockHeight(saved, viewportHeight);
      }
    }
  });
  $effect(() => {
    if (open && !TerminalWorkbench) {
      void import("./TerminalWorkbench.svelte").then((m) => {
        TerminalWorkbench = m.default;
      });
    }
  });
</script>

<svelte:window bind:innerHeight={viewportHeight} />

{#if open}
  <section
    class="terminal-drawer"
    data-testid="terminal-drawer"
    aria-label={t("Terminal")}
    style={`--terminal-dock-height:${height}px`}
  >
    <ResizeHandle
      value={height}
      min={MIN_TERMINAL_DOCK_HEIGHT}
      max={maxHeight}
      initial={DEFAULT_TERMINAL_DOCK_HEIGHT}
      label={t("Terminal height")}
      horizontal
      reverse
      onChange={updateHeight}
    />
    <div class="terminal-drawer-surface">
      {#if TerminalWorkbench}
        <TerminalWorkbench
          {store}
          visible={true}
          {commandLines}
          showHide
          onHide={onClose}
          {onOpenFile}
        />
      {:else}
        <div class="drawer-loading" role="status">{t("Starting terminal…")}</div>
      {/if}
    </div>
  </section>
{/if}

<style>
  .terminal-drawer {
    position: relative;
    display: flex;
    flex-direction: column;
    flex: none;
    height: var(--terminal-dock-height, 260px);
    min-width: 0;
    min-height: 0;
    border-top: 1px solid var(--line);
    background: var(--bg);
  }

  .terminal-drawer-surface {
    display: flex;
    flex-direction: column;
    flex: 1;
    min-width: 0;
    min-height: 0;
    overflow: hidden;
  }
  .drawer-loading { margin: auto; color: var(--muted); font-size: 13px; }

  @media (prefers-reduced-motion: no-preference) {
    .terminal-drawer-surface {
      transition: opacity 140ms var(--ease);
      @starting-style { opacity: 0; }
    }
  }
</style>
