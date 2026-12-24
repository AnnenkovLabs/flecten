<script lang="ts">
  import type { BrowserState } from "../../../../shared/browser";
  import type { BrowserProfile } from "../../../../shared/browser-library";
  import { addressTarget } from "../../lib/browser/address";
  import { profileName } from "../../lib/browser-library/logins";
  import { t } from "../../lib/i18n.svelte";
  import FloatingMenu from "../FloatingMenu.svelte";
  import Icon from "../Icon.svelte";

  interface Props {
    state: BrowserState | undefined;
    profiles: readonly BrowserProfile[];
    /** Pause the agent and draw on the page. */
    onDraw: () => void;
    /** Start the browser again with another profile, or with or without extensions. */
    onRestart: (options: { profile?: string; extensions?: boolean }) => void;
    onGo: (url: string) => void;
    onHistory: (to: "back" | "forward" | "reload" | "stop") => void;
    onPage: (operation: "new" | "select" | "close", id?: number) => void;
    onLogins: () => void;
    onClose: () => void;
  }

  let { state: browser, profiles, onDraw, onRestart, onGo, onHistory, onPage, onLogins, onClose }: Props = $props();

  let field = $state<HTMLInputElement>();
  let more = $state<HTMLButtonElement>();
  let menuOpen = $state(false);
  /** What the person is typing; otherwise the field follows the page. */
  let draft = $state<string | null>(null);
  let focusing = false;

  const open = $derived(browser?.status === "open");
  const pages = $derived(open ? (browser?.pages ?? []) : []);
  const page = $derived(pages.find((entry) => entry.active));
  /** The person does not drive: the window only shows where the page is. */
  const locked = $derived(open && browser?.control !== "person");
  const url = $derived(page?.url === "about:blank" ? "" : (page?.url ?? ""));
  const mode = $derived(
    !browser || browser.status === "closed"
      ? ""
      : [
          browser.mode === "devtools" ? "DevTools" : t("Browse"),
          browser.profile,
          browser.extensions ? "" : t("Without extensions"),
          browser.computer,
        ]
          .filter(Boolean)
          .join(" · "),
  );
  const name = (entry: { title: string; url: string }) =>
    entry.title || (entry.url === "about:blank" ? "" : entry.url) || t("New page");

  export function focusAddress(): void {
    field?.focus({ preventScroll: true });
  }

  function submit(event: SubmitEvent): void {
    event.preventDefault();
    if (locked) return;
    const target = addressTarget(field?.value ?? "");
    if (!target) return;
    field?.blur();
    onGo(target);
  }

  function keydown(event: KeyboardEvent): void {
    if (event.key !== "Escape") return;
    event.preventDefault();
    event.stopPropagation();
    draft = null;
    field?.blur();
  }
</script>

{#if pages.length > 1}
  <div class="pages">
    <div class="page-list" role="tablist" aria-label={t("Pages")}>
      {#each pages as entry (entry.id)}
        <div class="page" class:is-active={entry.active}>
          <button
            class="page-select"
            type="button"
            role="tab"
            aria-selected={entry.active}
            data-tooltip={name(entry)}
            disabled={locked}
            onclick={() => onPage("select", entry.id)}>{name(entry)}</button
          >
          {#if !locked}
            <button
              class="page-close"
              type="button"
              aria-label={t("Close {0}", [name(entry)])}
              onclick={() => onPage("close", entry.id)}><Icon name="x" size={12} /></button
            >
          {/if}
        </div>
      {/each}
    </div>
    <button class="st-icon-btn small" type="button" aria-label={t("New page")} data-tooltip={t("New page")} disabled={locked} onclick={() => onPage("new")}>
      <Icon name="plus" size={14} />
    </button>
  </div>
{/if}

<form class="row" onsubmit={submit}>
  <button class="st-icon-btn small" type="button" disabled={locked || !open || !browser?.canGoBack} aria-label={t("Back")} data-tooltip={t("Back")} onclick={() => onHistory("back")}>
    <Icon name="back" size={15} />
  </button>
  <button class="st-icon-btn small forward" type="button" disabled={locked || !open || !browser?.canGoForward} aria-label={t("Forward")} data-tooltip={t("Forward")} onclick={() => onHistory("forward")}>
    <Icon name="back" size={15} />
  </button>
  <button class="st-icon-btn small" type="button" disabled={locked || !open} aria-label={page?.loading ? t("Stop") : t("Reload")} data-tooltip={page?.loading ? t("Stop") : t("Reload")} onclick={() => onHistory(page?.loading ? "stop" : "reload")}>
    <Icon name={page?.loading ? "x" : "refresh"} size={15} />
  </button>
  <label class="address">
    <input
      bind:this={field}
      type="text"
      inputmode="url"
      spellcheck="false"
      autocomplete="off"
      autocapitalize="off"
      aria-label={t("Address or search")}
      placeholder={t("Address or search")}
      readonly={locked}
      value={draft ?? url}
      oninput={(event) => (draft = event.currentTarget.value)}
      onfocus={(event) => {
        focusing = true;
        event.currentTarget.select();
      }}
      onmouseup={(event) => {
        // The release of the focusing click would drop the selection.
        if (focusing) event.preventDefault();
        focusing = false;
      }}
      onblur={() => (draft = null)}
      onkeydown={keydown}
    />
    {#if mode}<span class="mode">{mode}</span>{/if}
  </label>
  {#if open}
    <button class="st-icon-btn small" type="button" disabled={browser?.control === "paused"} aria-label={t("Pause and draw")} data-tooltip={t("Pause and draw")} onclick={onDraw}>
      <Icon name="edit" size={15} />
    </button>
  {/if}
  <button class="st-icon-btn small" type="button" aria-label={t("Logins")} data-tooltip={t("Logins")} onclick={onLogins}>
    <Icon name="key" size={15} />
  </button>
  {#if browser && browser.status !== "closed" && !locked}
    <button class="st-icon-btn small" type="button" bind:this={more} aria-label={t("More")} aria-haspopup="menu" aria-expanded={menuOpen} data-tooltip={t("More")} onclick={() => (menuOpen = !menuOpen)}>
      <Icon name="more" size={16} />
    </button>
  {/if}
</form>

{#if menuOpen}
  <FloatingMenu role="menu" anchor={more ?? null} label={t("More")} width={220} preferred="below" align="end" onClose={() => (menuOpen = false)}>
    <div class="sidebar-action-list">
      <button
        type="button"
        role="menuitemcheckbox"
        aria-checked={!browser?.extensions}
        tabindex="-1"
        onclick={() => {
          menuOpen = false;
          onRestart({ extensions: !browser?.extensions });
        }}><span class="tick">{#if !browser?.extensions}<Icon name="check" />{/if}</span>{t("Without extensions")}</button
      >
      {#if profiles.length > 1}
        <hr />
        <p>{t("Profile")}</p>
        {#each profiles as profile (profile.id)}
          <button
            type="button"
            role="menuitemradio"
            aria-checked={profile.name === browser?.profile}
            tabindex="-1"
            onclick={() => {
              menuOpen = false;
              if (profile.name !== browser?.profile) onRestart({ profile: profile.id });
            }}><span class="tick">{#if profile.name === browser?.profile}<Icon name="check" />{/if}</span>{profileName(profile)}</button
          >
        {/each}
      {/if}
      <hr />
      <button
        type="button"
        role="menuitem"
        tabindex="-1"
        onclick={() => {
          menuOpen = false;
          onClose();
        }}><span class="tick"><Icon name="x" /></span>{t("Close browser")}</button
      >
    </div>
  </FloatingMenu>
{/if}

<style>
  .pages,
  .row {
    display: flex;
    flex: none;
    align-items: center;
    gap: 2px;
    min-width: 0;
    padding: 0 8px;
    border-bottom: 1px solid var(--line);
  }

  .pages {
    height: 36px;
    gap: 4px;
  }

  .row {
    height: 40px;
  }

  .page-list {
    display: flex;
    min-width: 0;
    gap: 2px;
    overflow-x: auto;
    scrollbar-width: none;
  }

  .page {
    display: flex;
    flex: 0 1 180px;
    align-items: center;
    min-width: 96px;
    height: 28px;
    border-radius: calc(6px * var(--round));
    color: var(--muted);
  }

  .page.is-active {
    background: var(--raised);
    color: var(--text);
  }

  .page:hover {
    color: var(--text);
  }

  .page-select:disabled {
    padding-right: 10px;
    cursor: default;
  }

  .page-select {
    flex: 1;
    min-width: 0;
    height: 100%;
    overflow: hidden;
    padding-left: 10px;
    border-radius: inherit;
    font-size: 12px;
    text-align: start;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .page-close {
    display: grid;
    flex: none;
    place-items: center;
    width: 24px;
    height: 24px;
    margin-right: 2px;
    border-radius: calc(5px * var(--round));
    opacity: 0;
  }

  .page:hover .page-close,
  .page:focus-within .page-close {
    opacity: 1;
  }

  @media (hover: none) {
    .page-close {
      opacity: 1;
    }
  }

  .page-close:hover {
    background: var(--raised-hover);
  }

  .small {
    width: var(--control-sm-h);
    height: var(--control-sm-h);
  }

  .st-icon-btn:disabled {
    cursor: default;
    opacity: 0.35;
  }

  .tick {
    display: grid;
    flex: none;
    place-items: center;
    width: 18px;
  }

  .forward :global(.icon) {
    scale: -1 1;
  }

  .address {
    display: flex;
    flex: 1;
    align-items: center;
    gap: 8px;
    min-width: 0;
    height: var(--control-sm-h);
    margin: 0 4px;
    padding: 0 10px;
    border-radius: calc(7px * var(--round));
    background: var(--surface);
    box-shadow: inset 0 0 0 1px var(--line);
    cursor: text;
  }

  .address:focus-within {
    box-shadow: inset 0 0 0 1px color-mix(in srgb, var(--primary) 62%, transparent);
  }

  .address input {
    flex: 1;
    width: 100%;
    min-width: 0;
    border: 0;
    outline: 0;
    background: none;
    color: var(--text);
    font-size: 12.5px;
    text-overflow: ellipsis;
  }

  .address input::placeholder {
    color: var(--muted);
    opacity: 1;
  }

  .mode {
    flex: none;
    max-width: 60%;
    overflow: hidden;
    color: var(--muted);
    font-size: 11.5px;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
</style>
