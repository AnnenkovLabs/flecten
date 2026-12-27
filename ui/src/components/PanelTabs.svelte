<script lang="ts">
  import { onMount, tick } from "svelte";
  import { isItemTab } from "../lib/dock/surface-id";
  import { tabStrip } from "../lib/dock/tab-strip";
  import { t } from "../lib/i18n.svelte";
  import type { WorkspaceSurface } from "../lib/workspace.svelte";
  import type { HeaderTab } from "../lib/workspace-surfaces";
  import Icon from "./Icon.svelte";
  import NewTabButton from "./NewTabButton.svelte";
  import SubagentAvatar from "./SubagentAvatar.svelte";

  interface Props {
    tabs: HeaderTab[];
    activeTab: WorkspaceSurface;
    hidden: boolean;
    onSelectTab: (tab: WorkspaceSurface) => void;
    onCloseTab: (tab: WorkspaceSurface) => void;
  }

  let { tabs, activeTab, hidden, onSelectTab, onCloseTab }: Props = $props();

  let tabList: HTMLDivElement;
  let gooX = $state(0);
  let gooWidth = $state(0);
  let gooReady = $state(false);

  function measureTabs(): void {
    if (!tabList) return;
    const active = tabList.querySelector<HTMLElement>(`[data-tab="${CSS.escape(activeTab)}"]`);
    if (!active) {
      gooReady = false;
      return;
    }
    // An item tab is its button and its close button: the pill covers both.
    const box = active.closest<HTMLElement>(".panel-item") ?? active;
    gooX = box.offsetLeft;
    gooWidth = box.offsetWidth;
    box.scrollIntoView({ block: "nearest", inline: "nearest" });
    if (!gooReady) requestAnimationFrame(() => (gooReady = true));
  }

  $effect(() => {
    activeTab;
    hidden;
    tabs;
    void tick().then(measureTabs);
  });

  onMount(() => {
    const observer = new ResizeObserver(measureTabs);
    observer.observe(tabList);
    return () => observer.disconnect();
  });

  function focusTab(id: WorkspaceSurface): void {
    // By name: leaving a tab that exists only while it is open shifts the others.
    tabList.querySelector<HTMLButtonElement>(`[data-tab="${CSS.escape(id)}"]`)?.focus();
  }

  function close(id: WorkspaceSurface): void {
    const restore = tabList.contains(document.activeElement);
    onCloseTab(id);
    if (restore) void tick().then(() => focusTab(activeTab));
  }

  function onKeydown(event: KeyboardEvent, index: number): void {
    const current = tabs[index];
    if (event.key === "Delete" && current && isItemTab(current.id)) {
      event.preventDefault();
      close(current.id);
      return;
    }
    if (!["ArrowLeft", "ArrowRight", "Home", "End"].includes(event.key)) return;
    event.preventDefault();

    let next = index;
    if (event.key === "ArrowLeft") next = (index - 1 + tabs.length) % tabs.length;
    if (event.key === "ArrowRight") next = (index + 1) % tabs.length;
    if (event.key === "Home") next = 0;
    if (event.key === "End") next = tabs.length - 1;

    const tab = tabs[next];
    if (!tab) return;
    onSelectTab(tab.id);
    void tick().then(() => focusTab(tab.id));
  }
</script>

{#snippet button(tab: HeaderTab, index: number)}
  <button
    class="panel-tab"
    class:is-active={activeTab === tab.id}
    id={`tab-${tab.id}`}
    data-tab={tab.id}
    type="button"
    role="tab"
    data-tooltip={[tab.tooltip ?? tab.label, tab.status].filter(Boolean).join(" · ")}
    aria-selected={activeTab === tab.id}
    aria-controls={`pane-${tab.id}`}
    tabindex={activeTab === tab.id ? 0 : -1}
    onclick={() => onSelectTab(tab.id)}
    onkeydown={(event) => onKeydown(event, index)}
  >
    <span class="tab-label">
      {#if tab.avatar !== undefined}
        <SubagentAvatar variant={tab.avatar} size={18} />
      {:else if tab.icon && isItemTab(tab.id)}
        <Icon name={tab.icon} size={13} />
      {/if}
      <span class:panel-name={isItemTab(tab.id)}>{tab.label}</span>
      {#if tab.detail}<span class="panel-detail">{tab.detail}</span>{/if}
      {#if tab.status}
        <span class="tab-status" aria-label={tab.status} data-state={tab.state}>
          {#if tab.state === "succeeded"}<Icon name="check" size={11} />{:else if tab.state === "failed" || tab.state === "interrupted"}<Icon name="x" size={11} />{:else if tab.state === "stopped"}<Icon name="stop" size={9} />{:else}·{/if}
        </span>
      {/if}
      {#if tab.count !== undefined && tab.count > 0}
        <span class="tab-count">{tab.count}</span>
      {/if}
    </span>
  </button>
{/snippet}

<header class="panel-head">
  <div class="panel-scroll" use:tabStrip>
    <div
      class="panel-tabs"
      role="tablist"
      aria-label={t("Task workspace")}
      bind:this={tabList}
    >
      <span
        class="tab-goo"
        class:is-ready={gooReady}
        aria-hidden="true"
        style={`--goo-x: ${gooX}px; --goo-width: ${gooWidth}px`}
      >
        <span class="tab-goo-trail"></span>
        <span class="tab-goo-pill"></span>
      </span>
      {#each tabs as tab, index (tab.id)}
        {#if isItemTab(tab.id)}
          <!-- svelte-ignore a11y_no_static_element_interactions -->
          <div
            class="panel-item"
            class:is-active={activeTab === tab.id}
            class:is-unsaved={tab.unsaved}
            onmousedown={(event) => { if (event.button === 1) event.preventDefault(); }}
            onauxclick={(event) => { if (event.button === 1) close(tab.id); }}
          >
            {@render button(tab, index)}
            <button
              class="panel-close"
              type="button"
              aria-label={t("Close {0}", [tab.label])}
              tabindex={activeTab === tab.id ? 0 : -1}
              data-tooltip={t("Close {0}", [tab.label])}
              onclick={() => close(tab.id)}
            >
              <Icon name="x" size={12} />
              {#if tab.unsaved}<span class="panel-unsaved" aria-hidden="true"></span>{/if}
            </button>
          </div>
        {:else}
          {@render button(tab, index)}
        {/if}
      {/each}
    </div>
  </div>
  <NewTabButton />
</header>

<style>
  .panel-head {
    display: flex;
    align-items: center;
    gap: 4px;
    min-width: 0;
    user-select: none;
  }

  .panel-scroll {
    min-width: 0;
    overflow-x: auto;
    scrollbar-width: none;
    mask-image: linear-gradient(
      to right,
      transparent,
      #000 var(--fade-start, 0px),
      #000 calc(100% - var(--fade-end, 0px)),
      transparent
    );
  }

  .panel-tabs {
    position: relative;
    display: flex;
    align-items: center;
    width: max-content;
    gap: 2px;
    min-height: var(--control-sm-h);
  }

  .tab-goo {
    position: absolute;
    inset: 0;
    z-index: 0;
    opacity: 0;
    pointer-events: none;
    filter: url(#goo);
    transition: opacity 220ms var(--ease);
  }

  .tab-goo.is-ready {
    opacity: 1;
  }

  .tab-goo:not(.is-ready) .tab-goo-pill,
  .tab-goo:not(.is-ready) .tab-goo-trail {
    transition: none;
  }

  .tab-goo-pill,
  .tab-goo-trail {
    position: absolute;
    top: 50%;
    left: var(--goo-x);
    width: var(--goo-width);
    height: var(--control-sm-h);
    translate: 0 -50%;
    border-radius: 999px;
    background: var(--raised);
    transition:
      left 420ms var(--ease-jelly),
      width 420ms var(--ease-jelly);
  }

  .tab-goo-trail {
    transition:
      left 640ms var(--ease-goo),
      width 640ms var(--ease-goo);
  }

  .panel-tab {
    position: relative;
    z-index: 1;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex: none;
    height: var(--control-sm-h);
    padding: 0 11px;
    border-radius: 999px;
    color: var(--muted);
    font-size: 12.5px;
    font-weight: 500;
    white-space: nowrap;
    transition: color 260ms var(--ease);
  }

  .tab-label {
    display: inline-flex;
    align-items: center;
    gap: 5px;
  }

  .panel-tab:focus-visible {
    outline: 2px solid var(--primary);
    outline-offset: -1px;
  }

  .panel-tab:hover {
    color: var(--text-2);
  }

  .panel-tab.is-active {
    color: var(--text);
  }

  .panel-item {
    position: relative;
    z-index: 1;
    display: inline-flex;
    flex: none;
    align-items: center;
  }

  .panel-item .panel-tab {
    padding-inline: 11px 4px;
  }

  .panel-name {
    max-width: 140px;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .panel-detail {
    max-width: 80px;
    overflow: hidden;
    color: var(--muted);
    font-weight: 400;
    text-overflow: ellipsis;
  }

  /* The close button keeps its place, so pointing at a tab moves nothing. */
  .panel-close {
    display: grid;
    place-items: center;
    width: 20px;
    height: 20px;
    margin-right: 4px;
    border-radius: 999px;
    color: var(--muted);
    opacity: 0;
  }

  .panel-item:is(.is-active, :hover, :focus-within, .is-unsaved) .panel-close {
    opacity: 1;
  }

  .panel-close:hover {
    background: color-mix(in srgb, var(--text) 10%, transparent);
    color: var(--text);
  }

  .panel-close:focus-visible {
    outline: 2px solid var(--primary);
    outline-offset: -2px;
  }

  .panel-unsaved {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: var(--text-2);
  }

  .panel-item.is-unsaved:not(:hover, :focus-within) .panel-close > :global(:not(.panel-unsaved)),
  .panel-item.is-unsaved:is(:hover, :focus-within) .panel-unsaved {
    display: none;
  }

  @media (pointer: coarse) {
    .panel-close { width: 44px; height: 44px; opacity: 1; }
  }

  .tab-count {
    display: inline-block;
    flex: none;
    min-width: 1ch;
    color: var(--muted);
    font-size: 11.5px;
    font-weight: 400;
    text-align: center;
    font-variant-numeric: tabular-nums;
  }

  .tab-status {
    color: var(--primary);
    font-weight: 800;
  }

  .tab-status[data-state="failed"],
  .tab-status[data-state="interrupted"] {
    color: var(--error);
  }

  .tab-status[data-state="stopped"] {
    color: var(--muted);
  }

  .tab-status[data-state="succeeded"] {
    color: var(--success);
  }

  .panel-tab.is-active .tab-count {
    color: var(--primary);
  }

  @media (prefers-reduced-motion: reduce) {
    .tab-goo,
    .tab-goo-pill,
    .tab-goo-trail,
    .panel-tab {
      transition: none;
    }
  }
</style>
