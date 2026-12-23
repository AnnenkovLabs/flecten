<script lang="ts">
  import { chatgpt } from "../lib/chatgpt.svelte";
  import { accountLeft, leftTone, poolLeft, resetText, windowName, windowSpan } from "../lib/chatgpt-format";
  import { t } from "../lib/i18n.svelte";
  import ChatGptAccounts from "./ChatGptAccounts.svelte";
  import FloatingMenu from "./FloatingMenu.svelte";

  let { hidden }: { hidden: boolean } = $props();

  const uid = $props.id();
  const menuId = `${uid}-limits`;
  let trigger = $state<HTMLButtonElement>();
  let open = $state(false);

  const account = $derived(chatgpt.active);
  const rows = $derived(chatgpt.pooled
    ? poolLeft(chatgpt.state.accounts, chatgpt.now)
    : account ? accountLeft(account, chatgpt.now) : []);
  const label = $derived(rows.length === 0
    ? t("ChatGPT limits are not known yet")
    : [t("ChatGPT limits"), ...(chatgpt.pooled ? [t("All accounts")] : []), ...rows.map((row) => t("{0}: {1}% left", [windowName(row.minutes), row.left]))].join(". "));
  const resets = $derived(chatgpt.pooled ? t("All accounts") : rows
    .flatMap((row) => row.resetAt !== undefined && row.resetAt > chatgpt.now
      ? [`${windowName(row.minutes)}: ${resetText(row.resetAt, chatgpt.now)}`]
      : [])
    .join("\n"));

  $effect(() => {
    if (hidden || !account) open = false;
  });

  function toggle(): void {
    open = !open;
    if (open) void chatgpt.refresh();
  }

  function takeFocus(node: HTMLElement): void {
    queueMicrotask(() => node.focus({ preventScroll: true }));
  }
</script>

{#if account}
  <button class="chatgpt-meter" class:is-open={open} type="button" bind:this={trigger}
    aria-label={label} data-tooltip={open ? undefined : resets || undefined}
    aria-haspopup="dialog" aria-expanded={open} aria-controls={open ? menuId : undefined} onclick={toggle}>
    {#each rows as row (row.minutes)}
      <span class="span">{windowSpan(row.minutes, "narrow")}</span>
      <span class="left" data-tone={leftTone(row.left)}>{row.left}%</span>
    {:else}
      <span class="span">–</span>
    {/each}
  </button>
{/if}

{#if open}
  <FloatingMenu id={menuId} anchor={trigger ?? null} label={t("ChatGPT limits")} width={300}
    maxHeight={440} align="end" onClose={() => open = false}
    onkeydown={(event) => { if (event.key === "Escape") event.stopPropagation(); }}>
    <div class="chatgpt-popover" tabindex="-1" use:takeFocus>
      <ChatGptAccounts />
    </div>
  </FloatingMenu>
{/if}

<style>
  .chatgpt-meter {
    display: grid;
    flex: none;
    grid-template-columns: auto auto;
    align-content: center;
    column-gap: 5px;
    height: 36px;
    padding: 0 6px;
    border-radius: var(--side-inner-radius, calc(7px * var(--round)));
    font-size: 11px;
    font-variant-numeric: tabular-nums;
    line-height: 13px;
    text-align: end;
    white-space: nowrap;
    transition: background var(--t-touch) var(--ease), color var(--t-touch) var(--ease);
  }

  .chatgpt-meter:hover,
  .chatgpt-meter.is-open {
    background: var(--raised);
  }

  .span {
    color: var(--muted);
  }

  .left {
    color: var(--text-2);
  }

  [data-tone="warning"] {
    color: var(--warning);
  }

  [data-tone="error"] {
    color: var(--error);
  }

  .chatgpt-popover {
    min-height: 0;
    overflow-y: auto;
    overscroll-behavior: contain;
    padding: 14px;
  }

  .chatgpt-popover:focus {
    outline: none;
  }

  @media (pointer: coarse) {
    .chatgpt-meter { min-height: 44px; }
  }
</style>
