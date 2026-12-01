<script lang="ts">
  import { onMount, tick } from "svelte";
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

  onMount(focusInput);

  $effect(() => {
    focusToken;
    focusInput();
  });
</script>

<div class="thread-search" role="search" aria-label={t("Search conversation")}>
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
    position: absolute;
    top: 10px;
    right: 18px;
    z-index: 8;
    display: flex;
    align-items: center;
    gap: 2px;
    width: min(372px, calc(100% - 28px));
    height: calc(var(--control-sm-h, 28px) + 10px);
    padding: 0 5px 0 10px;
    border-radius: 10px;
    background: var(--raised);
    box-shadow:
      0 0 0 1px var(--line-strong),
      0 10px 28px rgba(0, 0, 0, 0.44),
      inset 0 1px 0 rgba(240, 239, 237, 0.06);
    animation: search-enter 140ms var(--ease);
  }

  .thread-search:focus-within {
    box-shadow:
      0 0 0 1px color-mix(in srgb, var(--primary) 55%, transparent),
      0 10px 28px rgba(0, 0, 0, 0.48),
      inset 0 1px 0 rgba(240, 239, 237, 0.07);
  }

  @keyframes search-enter {
    from {
      opacity: 0;
      transform: translateY(-4px);
    }
    to {
      opacity: 1;
      transform: translateY(0);
    }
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
    min-width: 64px;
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
    font-size: 11.5px;
    font-variant-numeric: tabular-nums;
    line-height: 1.3;
    white-space: nowrap;
  }

  .search-count.is-empty {
    color: var(--error);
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
    border-radius: 6px;
    color: var(--muted);
    transition:
      background var(--t-touch) var(--ease),
      color var(--t-touch) var(--ease);
  }

  .search-btn.is-case {
    font-family: var(--mono);
    font-size: 11.5px;
    font-weight: 500;
    letter-spacing: -0.02em;
  }

  .search-btn:hover:not(:disabled) {
    background: rgba(240, 239, 237, 0.07);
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
    .thread-search {
      animation: none;
    }
  }
</style>
