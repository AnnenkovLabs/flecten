<script lang="ts">
  import { overlayPresence } from "../../lib/overlay-presence";
  import { tick } from "svelte";
  import type { TerminalTabInfo } from "../../../../shared/terminal";
  import { t } from "../../lib/i18n.svelte";
  import { macPlatform, modLabel } from "../../lib/platform";
  import FloatingMenu from "../FloatingMenu.svelte";
  import Icon from "../Icon.svelte";

  interface Props {
    tab: TerminalTabInfo;
    findOpen: boolean;
    focusRequest: number;
    findQuery: string;
    findCase: boolean;
    matchCount: number;
    matchIndex: number;
    contextMenu: {
      anchor: HTMLElement;
      opener: HTMLElement | undefined;
      point?: { x: number; y: number };
    } | null;
    onDismiss: () => void;
    hasSelection: boolean;
    onFindQuery: (value: string) => void;
    onToggleCase: () => void;
    onStepFind: (delta: number) => void;
    onCloseFind: () => void;
    onSendSelection:(()=>void)|undefined;
    onQuote: () => void;
    onCopy: () => void;
    onPaste: () => void;
    onSelectAll: () => void;
    onOpenFind: () => void;
    onClear: () => void;
    onRestart: () => void;
    onCloseTab: () => void;
  }

  let {
    tab,
    findOpen,
    focusRequest,
    onDismiss,
    findQuery,
    findCase,
    matchCount,
    matchIndex,
    contextMenu,
    hasSelection,
    onFindQuery,
    onToggleCase,
    onStepFind,
    onCloseFind,
    onSendSelection,onQuote,onCopy,
    onPaste,
    onSelectAll,
    onOpenFind,
    onClear,
    onRestart,
    onCloseTab,
  }: Props = $props();

  let findInput = $state<HTMLInputElement | null>(null);

  $effect(() => {
    if (findOpen) {
      void focusRequest;
      void tick().then(() => {
        findInput?.focus();
        findInput?.select();
      });
    }
  });

  function onFindKeydown(event: KeyboardEvent): void {
    if (event.isComposing || event.keyCode === 229) return;
    if (event.key === "Escape") {
      event.preventDefault();
      event.stopPropagation();
      onCloseFind();
    } else if (event.key === "Enter" && event.target === findInput) {
      event.preventDefault();
      onStepFind(event.shiftKey ? -1 : 1);
    }
  }
</script>

{#if findOpen}
  <div class="term-find inline-popover" transition:overlayPresence role="search" aria-label={t("Find in terminal")}>
    <input
      bind:this={findInput}
      onkeydown={onFindKeydown}
      type="text"
      placeholder={t("Find in terminal…")}
      value={findQuery}
      oninput={(event) => onFindQuery(event.currentTarget.value)}
      aria-label={t("Find in terminal")}
    />
    <span class="term-find-count" role="status" aria-atomic="true">
      {#if findQuery}
        {matchCount > 0 ? `${matchIndex + 1}/${matchCount}` : "0"}
      {/if}
    </span>
    <button
      class="term-find-btn"
      onkeydown={onFindKeydown}
      type="button"
      aria-pressed={findCase}
      aria-label={t("Match case")}
      data-tooltip={t("Match case")}
      onclick={onToggleCase}
    >
      Aa
    </button>
    <button
      class="term-find-btn"
      onkeydown={onFindKeydown}
      type="button"
      disabled={matchCount === 0}
      aria-label={t("Previous match")}
      data-tooltip={t("Previous match")}
      onclick={() => onStepFind(-1)}
    >
      <Icon name="arrow-up" size={13} />
    </button>
    <button
      class="term-find-btn"
      onkeydown={onFindKeydown}
      type="button"
      disabled={matchCount === 0}
      aria-label={t("Next match")}
      data-tooltip={t("Next match")}
      onclick={() => onStepFind(1)}
    >
      <Icon name="arrow-down" size={13} />
    </button>
    <button class="term-find-btn" onkeydown={onFindKeydown} type="button" aria-label={t("Close search")} data-tooltip={t("Close search")} onclick={onCloseFind}>
      <Icon name="x" size={13} />
    </button>
  </div>
{/if}

{#if contextMenu}
  <FloatingMenu
    class="term-menu"
    role="menu"
    label={t("Terminal")}
    anchor={contextMenu?.anchor ?? null}
    menuOpener={contextMenu?.opener}
    point={contextMenu?.point}
    preferred="below"
    width={264}
    onClose={onDismiss}
  >
    <button class="term-menu-item" type="button" role="menuitem" tabindex="-1" disabled={!hasSelection} onclick={onCopy}>
      <span>{t("Copy")}</span>
      <kbd>{macPlatform ? `${modLabel}+C` : "Ctrl+Shift+C"}</kbd>
    </button>
    {#if hasSelection}<button class="term-menu-item" type="button" role="menuitem" tabindex="-1" onclick={onQuote}>{t("Quote in message")}</button>{/if}
    {#if hasSelection && onSendSelection}<button class="term-menu-item" type="button" role="menuitem" tabindex="-1" onclick={onSendSelection}>{t("Send to line")}</button>{/if}
    <button class="term-menu-item" type="button" role="menuitem" tabindex="-1" onclick={onPaste}>
      <span>{t("Paste")}</span>
      <kbd>{macPlatform ? `${modLabel}+V` : "Ctrl+Shift+V"}</kbd>
    </button>
    <button class="term-menu-item" type="button" role="menuitem" tabindex="-1" onclick={onSelectAll}>
      <span>{t("Select all")}</span>
    </button>
    <div class="term-menu-divider"></div>
    <button class="term-menu-item" type="button" role="menuitem" tabindex="-1" onclick={onOpenFind}>
      <span>{t("Find in terminal")}</span>
      <kbd>{modLabel}+F</kbd>
    </button>
    <button class="term-menu-item" type="button" role="menuitem" tabindex="-1" onclick={onClear}>
      <span>{t("Clear terminal")}</span>
      <kbd>{macPlatform ? `${modLabel}+K` : "Ctrl+Shift+K"}</kbd>
    </button>
    <div class="term-menu-divider"></div>
    {#if tab.owner === "user"}
      <button class="term-menu-item" type="button" role="menuitem" tabindex="-1" onclick={onRestart}>
        <span>{t("Restart terminal")}</span>
      </button>
    {/if}
    <button class="term-menu-item term-close" type="button" role="menuitem" tabindex="-1" onclick={onCloseTab}>
      <span>{t("Close terminal")}</span>
    </button>
  </FloatingMenu>
{/if}
