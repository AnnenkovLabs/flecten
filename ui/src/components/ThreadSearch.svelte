<script lang="ts">
  import { tick } from "svelte";
  import { overlayPresence } from "../lib/overlay-presence";
  import { t } from "../lib/i18n.svelte";
  import { macPlatform } from "../lib/platform";
  import Icon from "./Icon.svelte";

  interface Props {
    query: string;
    index: number;
    count: number;
    matchCase: boolean;
    /** Changes when Ctrl+F is pressed again: the field takes focus and selects its text. */
    focusToken: number;
    onQueryChange: (next: string) => void;
    onToggleMatchCase: () => void;
    onStep: (delta: number) => void;
    onClose: () => void;
  }

  let {
    query = $bindable(),
    index,
    count,
    matchCase = $bindable(),
    focusToken,
    onQueryChange,
    onToggleMatchCase,
    onStep,
    onClose,
  }: Props = $props();

  let input = $state<HTMLInputElement | undefined>(undefined);
  const hasQuery = $derived(query.trim().length > 0);
  const label = $derived(
    !hasQuery ? "" : count === 0 ? t("none") : t("{0} of {1}", [index + 1, count]),
  );
  const mod = macPlatform ? "⌘" : "Ctrl";

  function focusInput(): void {
    void tick().then(() => {
      input?.focus();
      input?.select();
    });
  }

  function onKeydown(event: KeyboardEvent): void {
    if (event.isComposing) return;
    if (event.key === "Enter") {
      event.preventDefault();
      onStep(event.shiftKey ? -1 : 1);
    }
  }

  $effect(() => {
    focusToken;
    focusInput();
  });
</script>

<div class="thread-search inline-popover" transition:overlayPresence|global role="search" aria-label={t("Search conversation")}>
  <span class="search-icon" aria-hidden="true">
    <Icon name="search" size={14} />
  </span>
  <input
    bind:this={input}
    type="text"
    value={query}
    placeholder={t("Search conversation")}
    aria-label={t("Search conversation")}
    oninput={(event) => onQueryChange(event.currentTarget.value)}
    onkeydown={onKeydown}
  />
  {#if label}
    <span class="search-count" class:is-empty={hasQuery && count === 0} aria-live="polite">
      {label}
    </span>
  {/if}
  <span class="search-divider" aria-hidden="true"></span>
  <button
    class="search-btn is-case"
    type="button"
    aria-pressed={matchCase}
    aria-label={t("Match case")}
    data-tooltip={t("Match case")}
    onclick={onToggleMatchCase}
  >
    Aa
  </button>
  <button
    class="search-btn"
    type="button"
    aria-label={t("Previous match")}
    data-tooltip={`${t("Previous match")} (Shift+Enter)`}
    disabled={count === 0}
    onclick={() => onStep(-1)}
  >
    <Icon name="arrow-up" size={14} />
  </button>
  <button
    class="search-btn"
    type="button"
    aria-label={t("Next match")}
    data-tooltip={`${t("Next match")} (Enter)`}
    disabled={count === 0}
    onclick={() => onStep(1)}
  >
    <Icon name="arrow-down" size={14} />
  </button>
  <button
    class="search-btn"
    type="button"
    aria-label={t("Close search")}
    data-tooltip={`${t("Close search")} (Esc · ${mod}+F)`}
    onclick={onClose}
  >
    <Icon name="x" size={14} />
  </button>
</div>

<style>
  .thread-search {
    display: flex;
    flex: none;
    align-items: center;
    gap: 3px;
    width: min(var(--content-w), 100% - 32px);
    min-height: calc(var(--control-sm-h) + 12px);
    margin: 10px auto 0;
    padding: 5px 6px 5px 12px;
    border-radius: calc(10px * var(--round));
    background: var(--surface);
    box-shadow: inset 0 0 0 1px var(--line-strong);
  }

  .thread-search:focus-within {
    box-shadow: inset 0 0 0 1px color-mix(in srgb, var(--primary) 65%, transparent);
  }

  .search-icon {
    display: grid;
    place-items: center;
    flex: none;
    margin-right: 4px;
    color: var(--muted);
  }

  .thread-search input {
    flex: 1;
    min-width: 0;
    height: var(--control-sm-h, 28px);
    padding: 0 4px 0 0;
    border: 0;
    outline: 0;
    background: none;
    color: var(--text);
    font-size: 13px;
    line-height: 1.3;
  }

  .thread-search input::placeholder {
    color: var(--muted);
  }

  .search-count {
    flex: none;
    padding: 0 6px;
    color: var(--muted);
    font-size: 12px;
    font-variant-numeric: tabular-nums;
    line-height: 1.3;
    white-space: nowrap;
  }

  .search-count.is-empty {
    color: var(--text-2);
  }

  .search-divider {
    flex: none;
    width: 1px;
    height: 16px;
    margin: 0 3px;
    background: var(--line-strong);
  }

  .search-btn {
    display: grid;
    place-items: center;
    flex: none;
    width: var(--control-sm-h, 28px);
    height: var(--control-sm-h, 28px);
    border-radius: calc(6px * var(--round));
    color: var(--muted);
    transition:
      background-color var(--t-touch) var(--ease),
      color var(--t-touch) var(--ease);
  }

  .search-btn.is-case {
    font-family: var(--mono);
    font-size: 12px;
    font-weight: 500;
    letter-spacing: -0.02em;
  }

  .search-btn:hover:not(:disabled) {
    background: var(--raised-hover);
    color: var(--text);
  }

  .search-btn[aria-pressed="true"] {
    background: color-mix(in srgb, var(--primary) 18%, transparent);
    color: var(--primary);
  }

  .search-btn[aria-pressed="true"]:hover {
    background: color-mix(in srgb, var(--primary) 26%, transparent);
    color: var(--primary-hover);
  }

  .search-btn:disabled {
    opacity: 0.32;
    cursor: default;
  }

  @media (prefers-reduced-motion: reduce) {
    .search-btn { transition: none; }
  }
</style>
