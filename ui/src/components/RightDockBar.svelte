<script lang="ts">
  import { onMount } from "svelte";
  import { t } from "../lib/i18n.svelte";
  import type { DockSurfaceId } from "../lib/workspace.svelte";
  import type { DockSurfaceDescriptor } from "../lib/workspace-surfaces";
  import Icon from "./Icon.svelte";
  import SubagentAvatar from "./SubagentAvatar.svelte";
  import "./right-dock-bar.css";

  interface Props {
    openTabs: readonly DockSurfaceId[];
    activeTab: DockSurfaceId | null;
    surfaces: readonly DockSurfaceDescriptor[];
    maximized: boolean;
    onSelect: (id: DockSurfaceId) => void;
    onClose: (id: DockSurfaceId) => void;
    onAdd: (id: DockSurfaceId) => void;
    onMove: (fromId: DockSurfaceId, toId: DockSurfaceId) => void;
    onToggleMaximize: () => void;
    onCollapse: () => void;
  }

  let {
    openTabs,
    activeTab,
    surfaces,
    maximized,
    onSelect,
    onClose,
    onAdd,
    onMove,
    onToggleMaximize,
    onCollapse,
  }: Props = $props();

  let stripEl = $state<HTMLDivElement | null>(null);
  let addBtnEl = $state<HTMLButtonElement | null>(null);
  let menuOpen = $state(false);
  let menuPos = $state({ x: 0, y: 0 });
  let draggingId = $state<DockSurfaceId | null>(null);
  let dragOverId = $state<DockSurfaceId | null>(null);
  let dragStartX = 0;
  let dragMoved = $state(false);

  const surfaceById = $derived(new Map(surfaces.map((item) => [item.id, item])));
  const tabs = $derived(
    openTabs
      .map((id) => surfaceById.get(id))
      .filter((item): item is DockSurfaceDescriptor => Boolean(item)),
  );

  function onWheel(event: WheelEvent): void {
    if (!stripEl || event.ctrlKey || Math.abs(event.deltaX) >= Math.abs(event.deltaY)) return;
    if (stripEl.scrollWidth <= stripEl.clientWidth) return;
    stripEl.scrollLeft += event.deltaY;
    event.preventDefault();
  }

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
        onMove(draggingId, dragOverId);
      }
      draggingId = null;
      dragOverId = null;
    };

    window.addEventListener("pointermove", onPointerMove);
    window.addEventListener("pointerup", onPointerUp);
    window.addEventListener("pointercancel", onPointerUp);
  }

  function handleTabClick(id: DockSurfaceId): void {
    if (dragMoved) {
      dragMoved = false;
      return;
    }
    onSelect(id);
  }

  function handleMiddleDown(event: MouseEvent): void {
    if (event.button === 1) event.preventDefault();
  }

  function handleAuxClick(event: MouseEvent, id: DockSurfaceId): void {
    if (event.button !== 1) return;
    event.preventDefault();
    event.stopPropagation();
    onClose(id);
  }

  function toggleAddMenu(): void {
    if (menuOpen) {
      menuOpen = false;
      return;
    }
    const rect = addBtnEl?.getBoundingClientRect();
    if (rect) {
      menuPos = {
        x: Math.max(8, Math.min(rect.left, window.innerWidth - 204)),
        y: Math.min(rect.bottom + 6, window.innerHeight - 240),
      };
    }
    menuOpen = true;
  }

  function selectMenuSurface(id: DockSurfaceId): void {
    menuOpen = false;
    onAdd(id);
  }

  $effect(() => {
    const active = activeTab;
    if (!active || !stripEl) return;
    const node = stripEl.querySelector<HTMLElement>(`[data-dock-tab="${CSS.escape(active)}"]`);
    node?.scrollIntoView({ block: "nearest", inline: "nearest" });
  });

  onMount(() => {
    const onPointerDown = (event: PointerEvent): void => {
      if (!menuOpen) return;
      if ((event.target as HTMLElement | null)?.closest(".dock-add-wrap")) return;
      menuOpen = false;
    };
    const onKeydown = (event: KeyboardEvent): void => {
      if (menuOpen && event.key === "Escape") {
        event.preventDefault();
        event.stopPropagation();
        menuOpen = false;
        addBtnEl?.focus();
      }
    };
    window.addEventListener("pointerdown", onPointerDown);
    window.addEventListener("keydown", onKeydown, true);
    return () => {
      window.removeEventListener("pointerdown", onPointerDown);
      window.removeEventListener("keydown", onKeydown, true);
    };
  });
</script>

<header class="dock-bar" data-testid="right-dock-bar">
  <div class="dock-strip" role="tablist" aria-label={t("Open panels")} bind:this={stripEl} onwheel={onWheel}>
    {#each tabs as tab (tab.id)}
      {@const isActive = tab.id === activeTab}
      <!-- svelte-ignore a11y_no_static_element_interactions -->
      <div
        class="dock-tab"
        class:is-active={isActive}
        class:is-dragging={draggingId === tab.id && dragMoved}
        class:is-drop-target={dragOverId === tab.id}
        data-dock-tab={tab.id}
        onpointerdown={(event) => onTabPointerDown(event, tab.id)}
        onmousedown={handleMiddleDown}
        onauxclick={(event) => handleAuxClick(event, tab.id)}
      >
        <button
          class="dock-tab-select"
          type="button"
          role="tab"
          aria-selected={isActive}
          data-tooltip={tab.status ? `${tab.label} · ${tab.status}` : tab.label}
          onclick={() => handleTabClick(tab.id)}
        >
          {#if tab.avatar !== undefined}
            <SubagentAvatar variant={tab.avatar} size={16} />
          {:else}
            <Icon name={tab.icon} size={13} />
          {/if}
          <span class="dock-tab-label">{tab.label}</span>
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
          data-tooltip={t("Close {0}", [tab.label])}
          onclick={(event) => {
            event.stopPropagation();
            onClose(tab.id);
          }}
        >
          <Icon name="x" size={12} />
        </button>
      </div>
    {/each}

    <div class="dock-add-wrap">
      <button
        class="dock-icon-btn"
        type="button"
        bind:this={addBtnEl}
        aria-label={t("Open a panel")}
        aria-haspopup="menu"
        aria-expanded={menuOpen}
        data-tooltip={t("Open a panel")}
        onclick={toggleAddMenu}
      >
        <Icon name="plus" size={14} />
      </button>

      {#if menuOpen}
        <div
          class="dock-add-menu"
          role="menu"
          aria-label={t("Open a panel")}
          style:left={`${menuPos.x}px`}
          style:top={`${menuPos.y}px`}
        >
          {#each surfaces as item (item.id)}
            {@const opened = openTabs.includes(item.id)}
            <button
              class="dock-add-item"
              class:is-open={opened}
              type="button"
              role="menuitem"
              onclick={() => selectMenuSurface(item.id)}
            >
              {#if item.avatar !== undefined}
                <SubagentAvatar variant={item.avatar} size={16} />
              {:else}
                <Icon name={item.icon} size={14} />
              {/if}
              <span class="dock-add-label">{item.label}</span>
              {#if item.count !== undefined && item.count > 0}
                <span class="dock-tab-count">{item.count}</span>
              {:else if opened}
                <Icon name="check" size={12} />
              {/if}
            </button>
          {/each}
        </div>
      {/if}
    </div>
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
        onclick={onToggleMaximize}
      >
        <Icon name={maximized ? "shrink" : "expand"} size={14} />
      </button>
    {/if}
    <button
      class="dock-icon-btn"
      type="button"
      aria-label={t("Hide right panel")}
      data-tooltip={t("Hide right panel")}
      onclick={onCollapse}
    >
      <Icon name="panel-right-close" size={15} />
    </button>
  </div>
</header>
