<script lang="ts">
  import { tick } from "svelte";
  import type { TerminalTabInfo } from "../../../../shared/terminal";
  import { t } from "../../lib/i18n.svelte";
  import type { TerminalStore } from "../../lib/terminal/store.svelte";
  import Icon from "../Icon.svelte";

  interface Props {
    store: TerminalStore;
  }

  let { store }: Props = $props();
  const uid = $props.id();

  let editingId = $state<string | null>(null);
  let draftTitle = $state("");
  let editInput = $state<HTMLInputElement | null>(null);
  let railEl = $state<HTMLDivElement | null>(null);

  const userTabs = $derived(store.userTabs);
  const agentTabs = $derived(store.agentTabs);
  const showSections = $derived(userTabs.length > 0 && agentTabs.length > 0);

  function onWheel(event: WheelEvent): void {
    if (!railEl) return;
    if (railEl.scrollWidth <= railEl.clientWidth) return;
    if (Math.abs(event.deltaY) > Math.abs(event.deltaX)) {
      event.preventDefault();
      railEl.scrollLeft += event.deltaY;
    }
  }

  $effect(() => {
    const id = store.activeTab?.id;
    if (!id || !railEl) return;
    void tick().then(() => {
      railEl
        ?.querySelector<HTMLElement>('.term-tab-row.is-active')
        ?.scrollIntoView({ block: "nearest", inline: "nearest" });
    });
  });

  function startRename(tab: TerminalTabInfo): void {
    editingId = tab.id;
    draftTitle = store.displayTitle(tab);
    void tick().then(() => {
      editInput?.focus();
      editInput?.select();
    });
  }

  function focusTab(id: string): void {
    void tick().then(() => railEl?.querySelector<HTMLButtonElement>(
      `.term-tab-select[data-tab-id="${CSS.escape(id)}"]`,
    )?.focus());
  }

  function commitRename(tab: TerminalTabInfo): void {
    if (editingId !== tab.id) return;
    const next = draftTitle.trim();
    editingId = null;
    if (next && next !== tab.title) {
      void store.rename(tab.id, next);
    }
  }

  function cancelRename(): void {
    editingId = null;
  }

  function statusDotClass(tab: TerminalTabInfo): string {
    if (store.errors[tab.id]) return "is-error";
    if (!tab.running) return "is-exited";
    if (store.unreadIds[tab.id]) return "is-unread";
    return "";
  }

  function statusLabel(tab: TerminalTabInfo): string {
    if (!tab.running) {
      return tab.exitCode !== null
        ? t("Process exited with code {0}", [tab.exitCode])
        : t("Shell exited");
    }
    return tab.owner === "agent" ? t("Agent terminal") : tab.shellName;
  }

  function onListKeydown(event: KeyboardEvent): void {
    if (editingId) return;
    const target = event.target;
    if (!(target instanceof HTMLButtonElement) || !target.dataset.tabId) return;
    const all = [...userTabs, ...agentTabs];
    const index = all.findIndex((item) => item.id === target.dataset.tabId);
    if (index < 0) return;
    if (event.key === "F2") {
      event.preventDefault();
      const tab = all[index];
      if (tab) startRename(tab);
      return;
    }
    if (!["ArrowDown", "ArrowUp", "ArrowLeft", "ArrowRight", "Home", "End"].includes(event.key)) return;
    event.preventDefault();
    const delta = event.key === "ArrowDown" || event.key === "ArrowRight" ? 1 : -1;
    const next = event.key === "Home" ? all[0] : event.key === "End" ? all.at(-1)
      : all[(index + delta + all.length) % all.length];
    if (next) {
      store.select(next.id);
      focusTab(next.id);
    }
  }
</script>

{#snippet tabRow(tab: TerminalTabInfo)}
  {@const active = tab.id === store.activeTab?.id}
  {@const label = store.displayTitle(tab)}
  <div
    class="term-tab-row"
    class:is-active={active}
    class:is-agent={tab.owner === "agent"}
    role="presentation"
  >
    {#if editingId === tab.id}
      <input
        bind:this={editInput}
        class="term-tab-rename"
        type="text"
        aria-label={t("Rename terminal")}
        value={draftTitle}
        oninput={(event) => (draftTitle = event.currentTarget.value)}
        onblur={() => commitRename(tab)}
        onkeydown={(event) => {
          if (event.isComposing || event.keyCode === 229) return;
          if (event.key === "Enter") {
            event.preventDefault();
            commitRename(tab);
            focusTab(tab.id);
          } else if (event.key === "Escape") {
            event.preventDefault();
            event.stopPropagation();
            cancelRename();
            focusTab(tab.id);
          }
        }}
      />
    {:else}
      <button
        class="term-tab-select"
        type="button"
        role="tab"
        aria-selected={active}
        tabindex={active ? 0 : -1}
        data-tab-id={tab.id}
        aria-keyshortcuts="F2"
        aria-describedby={`term-status-${uid}-${tab.id}`}
        data-tooltip={`${label} (${statusLabel(tab)})`}
        onclick={() => store.select(tab.id)}
        ondblclick={() => startRename(tab)}
      >
        <span class="term-tab-icon" aria-hidden="true">
          <Icon name={tab.owner === "agent" ? "spark" : "terminal"} size={14} />
        </span>
        <span class="term-tab-label">{label}</span>
        <span class="term-tab-dot {statusDotClass(tab)}" aria-hidden="true"></span>
      </button>
      <span hidden id={`term-status-${uid}-${tab.id}`}>{statusLabel(tab)}</span>
      <button
        class="term-tab-close"
        tabindex={active ? 0 : -1}
        type="button"
        aria-label={t("Close terminal")}
        data-tooltip={t("Close terminal")}
        onclick={(event) => {
          event.stopPropagation();
          void store.close(tab.id);
        }}
      >
        <Icon name="x" size={12} />
      </button>
    {/if}
  </div>
{/snippet}

<!-- svelte-ignore a11y_interactive_supports_focus -->
<div
  class="term-rail"
  role="tablist"
  aria-label={t("Terminal tabs")}
  bind:this={railEl}
  onkeydown={onListKeydown}
  onwheel={onWheel}
>
  {#if showSections}
    <div class="term-rail-section">{t("Terminals")}</div>
  {/if}
  {#each userTabs as tab (tab.id)}
    {@render tabRow(tab)}
  {/each}

  {#if showSections}
    <div class="term-rail-section">{t("Agent terminals")}</div>
  {/if}
  {#each agentTabs as tab (tab.id)}
    {@render tabRow(tab)}
  {/each}
</div>
