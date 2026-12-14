<script lang="ts">
  import { tick } from "svelte";
  import "./sidebar-menu.css";
  import { t } from "../lib/i18n.svelte";
  import { themeState } from "../lib/theme.svelte";
  import type { Project } from "../lib/types";
  import Icon from "./Icon.svelte";
  import SidebarProjects from "./SidebarProjects.svelte";
  import SidebarUser from "./SidebarUser.svelte";
  import TwinCharacter from "./twin/TwinCharacter.svelte";

  interface Props {
    hidden: boolean;
    projects: Project[];
    activeTask: string;
    user: { name: string; initial: string };
    onRenameUser: (name: string) => void;
    onOpenSettings: () => void;
    onSelectTask: (id: string) => void;
    onNewTask: () => void;
    onRenameTask: (id: string, title: string) => void;
    onDeleteTask: (id: string) => void;
    onSelectProject?: (project: Project, taskId?: string) => void;
    onRemoveProject?: (project: Project) => void;
    onProjectTrust?: (project: Project) => void;
    twinActive?: boolean;
    onOpenTwin?: () => void;
    kanbanActive?: boolean;
    onOpenKanban?: () => void;
    reviewActive?: boolean;
    onOpenReview?: () => void;
  }

  let {
    hidden,
    projects,
    activeTask,
    user,
    onRenameUser,
    onOpenSettings,
    onSelectTask,
    onNewTask,
    onRenameTask,
    onDeleteTask,
    onSelectProject, onRemoveProject, onProjectTrust,
    twinActive = false,
    onOpenTwin,
    kanbanActive = false,
    onOpenKanban,
    reviewActive = false,
    onOpenReview,
  }: Props = $props();

  let query = $state("");
  let searchInput: HTMLInputElement;
  let servicesNav = $state<HTMLElement | null>(null);
  let servicePillReady = $state(false);
  let servicePillTop = $state(0);
  let servicePillLeft = $state(0);
  let servicePillWidth = $state(0);
  let servicePillHeight = $state(30);
  let servicePillRaf = 0;

  const activeService = $derived(
    kanbanActive ? "kanban" : reviewActive ? "review" : twinActive ? "twin" : null,
  );

  function cancelServicePillRaf(): void {
    if (!servicePillRaf) return;
    cancelAnimationFrame(servicePillRaf);
    servicePillRaf = 0;
  }

  function measureServicePill(): void {
    cancelServicePillRaf();
    if (hidden || !servicesNav || !activeService) {
      servicePillReady = false;
      return;
    }
    const active = servicesNav.querySelector<HTMLElement>(
      `[data-service="${activeService}"]`,
    );
    if (!active) {
      servicePillReady = false;
      return;
    }
    servicePillTop = active.offsetTop;
    servicePillLeft = active.offsetLeft;
    servicePillWidth = active.offsetWidth;
    servicePillHeight = active.offsetHeight;
    if (!servicePillReady) {
      servicePillRaf = requestAnimationFrame(() => {
        servicePillRaf = 0;
        servicePillReady = Boolean(active.isConnected && !hidden && activeService);
      });
    }
  }

  function clearSearch(): void {
    query = "";
    searchInput.focus();
  }

  function onSearchKeydown(event: KeyboardEvent): void {
    if (event.key !== "Escape" || event.isComposing) return;
    event.stopPropagation();
    if (query) {
      event.preventDefault();
      clearSearch();
    }
  }

  $effect(() => {
    activeService;
    hidden;
    servicesNav;
    themeState.current;
    void tick().then(measureServicePill);
    return cancelServicePillRaf;
  });

  $effect(() => {
    const nav = servicesNav;
    if (!nav) return;
    const observer = new ResizeObserver(measureServicePill);
    observer.observe(nav);
    return () => observer.disconnect();
  });
</script>

<aside class="sidebar" inert={hidden} aria-label={t("Projects and tasks")}>
  <div class="side-top">
    <button class="side-action side-action--new" type="button" data-tooltip={t("New task")} onclick={onNewTask}>
      <span class="side-icon" aria-hidden="true">
        <Icon name={themeState.current === "obsidian-prism" ? "edit" : "plus"} size={15} />
      </span>
      <span>{t("New task")}</span>
    </button>
    <div class="side-search">
      <span class="side-icon" aria-hidden="true"><Icon name="search" size={14} /></span>
      <input
        bind:this={searchInput}
        bind:value={query}
        type="text"
        placeholder={t("Search tasks")}
        aria-label={t("Search tasks")}
        onkeydown={onSearchKeydown}
      />
      {#if query}
        <button
          class="search-clear"
          type="button"
          aria-label={t("Clear search")}
          data-tooltip={t("Clear search")}
          onclick={clearSearch}
        >
          <Icon name="x" size={13} />
        </button>
      {/if}
    </div>
  </div>

  {#if onOpenKanban || onOpenReview || onOpenTwin}
    <nav class="side-services" bind:this={servicesNav} aria-label={t("Project tools")}>
      <span
        class="service-goo"
        class:is-ready={servicePillReady}
        aria-hidden="true"
        style={`--goo-top: ${servicePillTop}px; --goo-left: ${servicePillLeft}px; --goo-width: ${servicePillWidth}px; --goo-height: ${servicePillHeight}px`}
      >
        <span class="service-goo-trail"></span>
        <span class="service-goo-pill"></span>
      </span>
      {#if onOpenKanban}
        <button
          class="side-action side-action--kanban"
          class:is-current={kanbanActive}
          data-service="kanban"
          aria-pressed={kanbanActive}
          type="button"
          onclick={onOpenKanban}
        >
          <span class="side-icon" aria-hidden="true"><Icon name="kanban" size={15} /></span>
          <span>{t("Kanban")}</span>
        </button>
      {/if}
      {#if onOpenReview}
        <button
          class="side-action side-action--review"
          class:is-current={reviewActive}
          data-service="review"
          aria-pressed={reviewActive}
          type="button"
          onclick={onOpenReview}
        >
          <span class="side-icon" aria-hidden="true"><Icon name="review" size={15} /></span>
          <span>{t("Code review")}</span>
        </button>
      {/if}
      {#if onOpenTwin}
        <button
          class="side-action side-action--twin"
          class:is-current={twinActive}
          data-service="twin"
          aria-pressed={twinActive}
          type="button"
          onclick={onOpenTwin}
        >
          <span class="side-icon side-twin-icon" aria-hidden="true"><TwinCharacter compact /></span>
          <span>Twin</span>
        </button>
      {/if}
    </nav>
  {/if}

  <SidebarProjects {projects} {activeTask} {query} {hidden}
    {onSelectTask} {onRenameTask} {onDeleteTask}
    {onSelectProject} {onRemoveProject} {onProjectTrust} />

  <SidebarUser {hidden} {user} onRename={onRenameUser} {onOpenSettings} />
</aside>

<style>
  .sidebar {
    --side-row-h: 30px;
    --side-well: light-dark(var(--surface), color-mix(in srgb, var(--sidebar) 86%, black));
    --side-well-deep: light-dark(var(--bg), color-mix(in srgb, var(--sidebar) 64%, black));
    --side-well-radius: 12px;
    --side-inner-radius: 7px;
    --side-well-shadow:
      inset 0 2px 5px light-dark(transparent, rgba(0, 0, 0, 0.42)),
      inset 0 0 0 1px light-dark(var(--line), rgba(0, 0, 0, 0.42)),
      0 1px 0 rgba(240, 239, 237, 0.036);
    --side-well-deep-shadow:
      inset 0 3px 8px light-dark(transparent, rgba(0, 0, 0, 0.52)),
      inset 0 0 0 1px light-dark(var(--line), rgba(0, 0, 0, 0.48)),
      0 1px 0 rgba(240, 239, 237, 0.042);
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding: 0 8px 8px;
    min-width: 0;
    min-height: 0;
    overflow: clip;
    background: var(--shell-frame, var(--sidebar));
    user-select: none;
  }

  .side-top,
  .side-services {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: 4px;
    padding: 6px;
    border-radius: var(--side-well-radius);
    background: var(--side-well);
    box-shadow: var(--side-well-shadow);
  }

  .side-services {
    position: relative;
    gap: 2px;
  }

  .service-goo {
    position: absolute;
    inset: 0;
    z-index: 0;
    opacity: 0;
    pointer-events: none;
    filter: url(#goo);
    transition: opacity 160ms var(--ease);
  }

  .service-goo.is-ready {
    opacity: 1;
  }

  .service-goo:not(.is-ready) .service-goo-pill,
  .service-goo:not(.is-ready) .service-goo-trail {
    transition: none;
  }

  .service-goo-pill,
  .service-goo-trail {
    position: absolute;
    top: 0;
    left: 0;
    width: var(--goo-width);
    height: var(--goo-height);
    translate: var(--goo-left) var(--goo-top);
    border-radius: var(--side-inner-radius);
    background: var(--raised);
    transition: translate 180ms var(--ease);
  }

  .service-goo-trail {
    transition: translate 240ms var(--ease);
  }

  .side-services .side-action {
    position: relative;
    z-index: 1;
  }

  .side-services .side-action.is-current {
    font-weight: 600;
    background: transparent;
    color: var(--text);
  }

  .side-services .side-action.is-current .side-icon {
    color: var(--text-2);
  }

  .side-services .side-action.is-current:hover {
    background: transparent;
  }

  .side-action {
    display: flex;
    align-items: center;
    gap: 8px;
    height: max(var(--side-row-h), var(--control-sm-h));
    padding: 0 8px;
    border-radius: var(--side-inner-radius);
    color: var(--text-2);
    font-size: 13px;
    font-weight: 500;
    text-align: left;
    transition:
      background 140ms var(--ease),
      color 140ms var(--ease);
  }

  .side-icon {
    display: grid;
    place-items: center;
    width: 16px;
    height: 16px;
    flex: none;
    color: var(--muted);
    transition: color 140ms var(--ease);
  }

  .side-twin-icon {
    overflow: visible;
  }

  .side-twin-icon :global(.twin-character.compact) {
    width: 19px;
    height: 19px;
  }

  .side-action:hover {
    background: color-mix(in srgb, var(--text) 5%, transparent);
    color: var(--text);
  }

  .side-action:hover .side-icon {
    color: var(--text-2);
  }

  .side-search {
    display: flex;
    align-items: center;
    gap: 8px;
    height: max(var(--side-row-h), var(--control-sm-h));
    padding: 0 0 0 8px;
    border-radius: 7px;
    background: var(--side-well-deep);
    box-shadow: inset 0 0 0 1px var(--line);
    transition:
      background 200ms var(--ease),
      box-shadow 200ms var(--ease);
  }

  .side-search:focus-within {
    background: var(--side-well-deep);
    box-shadow: 0 0 0 1px color-mix(in srgb, var(--primary) 55%, transparent);
  }

  .side-search :global(.icon) {
    flex: none;
    color: var(--muted);
  }

  .side-search input {
    width: 0;
    flex: 1;
    min-width: 0;
    height: 100%;
    border: 0;
    outline: 0;
    background: none;
    color: var(--text);
    font-size: 13px;
  }

  .side-search input::placeholder {
    color: var(--muted);
  }

  .search-clear {
    position: relative;
    display: grid;
    place-items: center;
    width: var(--control-h);
    height: 100%;
    transition: background-color var(--t-touch) var(--ease), color var(--t-touch) var(--ease);
    flex: none;
    border-radius: 6px;
    color: var(--muted);
  }

  .side-search:has(:focus-visible) {
    outline: 2px solid var(--primary);
    outline-offset: 1px;
  }

  .search-clear:hover {
    background: color-mix(in srgb, var(--text) 6%, transparent);
    color: var(--text-2);
  }

  @media (prefers-reduced-motion: reduce) {
    .service-goo,
    .service-goo-pill,
    .service-goo-trail {
      transition: none;
    }
  }
</style>
