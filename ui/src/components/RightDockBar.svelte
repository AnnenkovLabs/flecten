<script lang="ts">
  import { tick } from "svelte";
  import { useDock } from "../lib/dock/dock.svelte";
  import { tabStrip } from "../lib/dock/tab-strip";
  import { t } from "../lib/i18n.svelte";
  import type { DockSurfaceId } from "../lib/workspace.svelte";
  import type { DockSurfaceDescriptor } from "../lib/workspace-surfaces";
  import FloatingMenu from "./FloatingMenu.svelte";
  import Icon from "./Icon.svelte";
  import NewTabButton from "./NewTabButton.svelte";
  import SubagentAvatar from "./SubagentAvatar.svelte";
  import "./right-dock-bar.css";

  const dock = useDock()!;
  const workspace = dock.workspace;

  let stripEl = $state<HTMLDivElement | null>(null);
  let draggingId = $state<DockSurfaceId | null>(null);
  let dragOverId = $state<DockSurfaceId | null>(null);
  let dragStartX = 0;
  let dragMoved = $state(false);
  let menu = $state<{
    id: DockSurfaceId;
    anchor: HTMLElement;
    point: { x: number; y: number };
  } | null>(null);

  const activeTab = $derived(workspace.activeDockTab);
  const maximized = $derived(workspace.dockMaximized);
  const tabs = $derived.by(() => {
    const known = new Map([...dock.place.panels(), ...dock.items()].map((item) => [item.id, item]));
    return workspace.dockTabs
      .map((id) => known.get(id))
      .filter((item): item is DockSurfaceDescriptor => Boolean(item));
  });
  const menuIndex = $derived(tabs.findIndex((tab) => tab.id === menu?.id));

  function onTabPointerDown(event: PointerEvent, id: DockSurfaceId): void {
    if (event.button !== 0 || tabs.length <= 1) return;
    if ((event.target as HTMLElement | null)?.closest(".dock-tab-close")) return;
    dragStartX = event.clientX;
    dragMoved = false;
    draggingId = id;
    dragOverId = null;

    const onPointerMove = (moveEvent: PointerEvent): void => {
      if (!draggingId) return;
      if (!dragMoved && Math.abs(moveEvent.clientX - dragStartX) < 6) return;
      dragMoved = true;
      workspace.keepDockTab(id);
      const hit = document.elementFromPoint(moveEvent.clientX, moveEvent.clientY);
      const overId = hit?.closest<HTMLElement>("[data-dock-tab]")?.dataset.dockTab as
        | DockSurfaceId
        | undefined;
      dragOverId = overId && overId !== draggingId ? overId : null;
    };

    const onPointerUp = (): void => {
      window.removeEventListener("pointermove", onPointerMove);
      window.removeEventListener("pointerup", onPointerUp);
      window.removeEventListener("pointercancel", onPointerUp);
      if (dragMoved && draggingId && dragOverId && draggingId !== dragOverId) {
        workspace.moveDockTab(draggingId, dragOverId);
      }
      draggingId = null;
      dragOverId = null;
    };

    window.addEventListener("pointermove", onPointerMove);
    window.addEventListener("pointerup", onPointerUp);
    window.addEventListener("pointercancel", onPointerUp);
  }

  function focusTab(id: DockSurfaceId): void {
    const tab = stripEl?.querySelector<HTMLButtonElement>(`[data-dock-tab="${CSS.escape(id)}"] [role=tab]`);
    tab?.focus();
  }

  /** After tabs are gone the focus that stood on the row goes to the tab now on screen. */
  function keepFocus(close: () => void): void {
    const restore = stripEl?.contains(document.activeElement);
    close();
    if (restore) void tick().then(() => {
      if (workspace.activeDockTab) focusTab(workspace.activeDockTab);
      else document.querySelector<HTMLButtonElement>("[data-right-panel-toggle]")?.focus();
    });
  }

  function closeTab(id: DockSurfaceId): void {
    keepFocus(() => workspace.closeDockTab(id));
  }

  function select(id: DockSurfaceId): void {
    workspace.openInDock(id, true);
  }

  function fromMenu(action: (id: DockSurfaceId, index: number) => void): void {
    const id = menu?.id;
    const index = menuIndex;
    menu = null;
    if (!id) return;
    action(id, index);
    void tick().then(() => {
      if (workspace.activeDockTab) focusTab(workspace.activeDockTab);
    });
  }

  function closeMany(keep: DockSurfaceId, ids: readonly DockSurfaceDescriptor[]): void {
    const wasActive = ids.some((tab) => tab.id === activeTab);
    for (const tab of ids) workspace.closeDockTab(tab.id);
    if (wasActive) select(keep);
  }

  function openMenu(event: MouseEvent, id: DockSurfaceId): void {
    event.preventDefault();
    const anchor = (event.currentTarget as HTMLElement).querySelector<HTMLElement>("[role=tab]");
    if (anchor) menu = { id, anchor, point: { x: event.clientX, y: event.clientY } };
  }

  function onTabKeydown(event: KeyboardEvent, index: number): void {
    if (event.defaultPrevented || event.altKey || event.metaKey || event.ctrlKey || event.isComposing) return;
    if (event.key === "Delete") {
      const tab = tabs[index];
      if (tab) { event.preventDefault(); closeTab(tab.id); }
      return;
    }
    let next: number;
    if (event.key === "ArrowRight") next = (index + 1) % tabs.length;
    else if (event.key === "ArrowLeft") next = (index + tabs.length - 1) % tabs.length;
    else if (event.key === "Home") next = 0;
    else if (event.key === "End") next = tabs.length - 1;
    else return;
    const tab = tabs[next];
    if (!tab) return;
    event.preventDefault();
    select(tab.id);
    void tick().then(() => focusTab(tab.id));
  }

  function handleTabClick(id: DockSurfaceId): void {
    if (dragMoved) {
      dragMoved = false;
      return;
    }
    select(id);
  }

  function handleMiddleDown(event: MouseEvent): void {
    if (event.button === 1) event.preventDefault();
  }

  function handleAuxClick(event: MouseEvent, id: DockSurfaceId): void {
    if (event.button !== 1) return;
    event.preventDefault();
    event.stopPropagation();
    closeTab(id);
  }

  $effect(() => {
    const active = activeTab;
    if (!active || !stripEl) return;
    const node = stripEl.querySelector<HTMLElement>(`[data-dock-tab="${CSS.escape(active)}"]`);
    node?.scrollIntoView({ block: "nearest", inline: "nearest" });
  });
</script>

<header class="dock-bar" data-testid="right-dock-bar">
  <div class="dock-row">
    <div class="dock-strip" bind:this={stripEl} use:tabStrip>
      <div class="dock-tab-list" role="tablist" aria-label={t("Open panels")}>
      {#each tabs as tab, index (tab.id)}
        {@const isActive = tab.id === activeTab}
        <!-- svelte-ignore a11y_no_static_element_interactions -->
        <div
          class="dock-tab"
          class:is-active={isActive}
          class:is-preview={workspace.previewTab === tab.id}
          class:is-unsaved={tab.unsaved}
          class:is-dragging={draggingId === tab.id && dragMoved}
          class:is-drop-target={dragOverId === tab.id}
          data-dock-tab={tab.id}
          onpointerdown={(event) => onTabPointerDown(event, tab.id)}
          onmousedown={handleMiddleDown}
          onauxclick={(event) => handleAuxClick(event, tab.id)}
          ondblclick={() => workspace.keepDockTab(tab.id)}
          oncontextmenu={(event) => openMenu(event, tab.id)}
        >
          <button
            class="dock-tab-select"
            type="button"
            role="tab"
            id={`dock-tab-${tab.id}`}
            aria-controls={`pane-${tab.id}`}
            aria-selected={isActive}
            aria-describedby={tab.status || tab.unsaved ? `dock-status-${tab.id}` : undefined}
            tabindex={isActive || (activeTab === null && index === 0) ? 0 : -1}
            onkeydown={(event) => onTabKeydown(event, index)}
            data-tooltip={[tab.tooltip ?? tab.label, tab.status].filter(Boolean).join(" · ")}
            onclick={() => handleTabClick(tab.id)}
          >
            {#if tab.avatar !== undefined}
              <SubagentAvatar variant={tab.avatar} size={16} />
            {:else}
              <Icon name={tab.icon} size={13} />
            {/if}
            <span class="dock-tab-label">{tab.label}</span>
            {#if tab.detail}<span class="dock-tab-detail">{tab.detail}</span>{/if}
            {#if tab.status || tab.unsaved}
              <span id={`dock-status-${tab.id}`} hidden>
                {[tab.status, tab.unsaved ? t("Unsaved changes") : ""].filter(Boolean).join(", ")}
              </span>
            {/if}
            {#if tab.count !== undefined && tab.count > 0}
              <span class="dock-tab-count">{tab.count}</span>
            {/if}
            {#if tab.state === "running"}
              <span class="dock-tab-dot" aria-hidden="true"></span>
            {/if}
          </button>
          <button
            class="dock-tab-close"
            type="button"
            aria-label={t("Close {0}", [tab.label])}
            tabindex={isActive ? 0 : -1}
            data-tooltip={t("Close {0}", [tab.label])}
            onclick={(event) => {
              event.stopPropagation();
              closeTab(tab.id);
            }}
          >
            <Icon name="x" size={12} />
            {#if tab.unsaved}<span class="dock-tab-unsaved" aria-hidden="true"></span>{/if}
          </button>
        </div>
      {/each}
      </div>
    </div>
    <NewTabButton />
  </div>

  <div class="dock-actions">
    {#if activeTab}
      <button
        class="dock-icon-btn"
        class:is-active={maximized}
        type="button"
        aria-pressed={maximized}
        aria-label={maximized ? t("Restore panel size") : t("Maximize panel")}
        data-tooltip={maximized ? t("Restore panel size") : t("Maximize panel")}
        onclick={() => workspace.toggleDockMaximized()}
      >
        <Icon name={maximized ? "shrink" : "expand"} size={14} />
      </button>
    {/if}
    <button
      class="dock-icon-btn"
      type="button"
      aria-label={t("Hide right panel")}
      data-tooltip={t("Hide right panel")}
      onclick={() => workspace.toggleDockOpen()}
    >
      <Icon name="panel-right-close" size={15} />
    </button>
  </div>
</header>

{#if menu && menuIndex >= 0}
  <FloatingMenu
    anchor={menu?.anchor ?? null}
    point={menu?.point}
    role="menu"
    label={t("Actions: {0}", [tabs[menuIndex]?.label])}
    width={220}
    preferred="below"
    class="dock-tab-menu"
    onClose={() => (menu = null)}
  >
    {#if workspace.previewTab === menu?.id}
      <button type="button" role="menuitem" tabindex="-1" onclick={() => fromMenu((id) => workspace.keepDockTab(id))}>
        {t("Keep open")}
      </button>
    {/if}
    <button type="button" role="menuitem" tabindex="-1" onclick={() => fromMenu(closeTab)}>
      {t("Close")}
    </button>
    {#if tabs.length > 1}
      <button type="button" role="menuitem" tabindex="-1" onclick={() => fromMenu((id) => closeMany(id, tabs.filter((tab) => tab.id !== id)))}>
        {t("Close others")}
      </button>
    {/if}
    {#if menuIndex < tabs.length - 1}
      <button type="button" role="menuitem" tabindex="-1" onclick={() => fromMenu((id, index) => closeMany(id, tabs.slice(index + 1)))}>
        {t("Close to the right")}
      </button>
    {/if}
    {#if workspace.canReopen}
      <hr />
      <button type="button" role="menuitem" tabindex="-1" onclick={() => fromMenu(() => dock.reopen())}>
        {t("Reopen closed tab")}
      </button>
    {/if}
  </FloatingMenu>
{/if}
