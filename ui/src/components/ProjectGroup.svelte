<script lang="ts">
  import { browser } from "../lib/remote/state.svelte";
  import { copyText } from "../lib/clipboard.svelte";
  import type { PlaceMark } from "../lib/computers/status";
  import { revealPath } from "../lib/desktop";
  import { t } from "../lib/i18n.svelte";
  import FloatingMenu from "./FloatingMenu.svelte";
  import { toast } from "../lib/toast.svelte";
  import type { Project } from "../lib/types";
  import Icon from "./Icon.svelte";
  import MorphIcon from "./MorphIcon.svelte";
  import SidebarChatDrawer from "./SidebarChatDrawer.svelte";
  import TaskFamily from "./TaskFamily.svelte";
  import { familyWaits, taskFamilies } from "../lib/task-families";

  interface Props {
    project: Project;
    /** Set for a folder of an added computer. */
    place?: PlaceMark | undefined;
    activeTask: string;
    onSelectTask: (id: string) => void;
    onRenameTask: (id: string, title: string) => void;
    onDeleteTask: (id: string) => void;
    onSelectProject?: ((project: Project, taskId?: string) => void) | undefined;
    onRemoveProject?: ((project: Project) => void) | undefined;
    onProjectTrust?: ((project: Project) => void) | undefined;
    expanded: boolean;
    searching: boolean;
    onToggle: () => void;
    draggable: boolean;
    dragging: boolean;
    dropSide: "before" | "after" | undefined;
    onDragStart: (event: DragEvent) => void;
    onDragEnd: () => void;
    onDragOver: (event: DragEvent, after: boolean) => void;
    onDragLeave: () => void;
    onDrop: (event: DragEvent) => void;
    onMoveUp: (() => void) | undefined;
    onMoveDown: (() => void) | undefined;
  }

  let {
    project, place, activeTask, onSelectTask, onRenameTask, onDeleteTask, onSelectProject,
    onRemoveProject, onProjectTrust, expanded, searching, onToggle, draggable, dragging,
    dropSide, onDragStart, onDragEnd, onDragOver, onDragLeave, onDrop, onMoveUp, onMoveDown,
  }: Props = $props();
  const id = $props.id();
  const menuId = `${id}-menu`;
  const tasksId = `${id}-tasks`;
  const initialLimit = 5;
  const pageSize = 7;
  let limit = $state(initialLimit);
  const tasks = $derived(project.tasks ?? []);
  const families = $derived(taskFamilies(tasks));
  const visibleFamilies = $derived(searching ? families : families.filter((family, index) => index < limit || familyWaits(family)));
  const waiting = $derived(!expanded && tasks.some((task) => task.status === "waiting"));
  const newTaskLabel = $derived(t("New task in {0}", [project.name]));
  let menuOpen = $state(false);
  let menuFocus = $state<"first" | "last">("first");
  let opener = $state<HTMLElement>();
  let row: HTMLDivElement;
  let options = $state<HTMLButtonElement>();

  function showMenu(from: HTMLElement | undefined, last = false): void {
    opener = from;
    menuFocus = last ? "last" : "first";
    menuOpen = true;
  }

  function contextMenu(event: MouseEvent): void {
    event.preventDefault();
    showMenu(event.target instanceof Element ? event.target.closest<HTMLButtonElement>("button:enabled") ?? options : options);
  }

  function closeMenu(): void {
    menuOpen = false;
    (opener?.isConnected ? opener : options)?.focus({ preventScroll: true });
  }

  function selectTask(id: string): void {
    if (project.current || !onSelectProject) onSelectTask(id);
    else onSelectProject(project, id);
  }
  function showMore(): void {
    limit = visibleFamilies.length + (limit === initialLimit ? pageSize - initialLimit : pageSize);
  }
  function dragOver(event: DragEvent): void {
    const bounds = row.getBoundingClientRect();
    onDragOver(event, event.clientY >= bounds.top + bounds.height / 2);
  }
  function dragLeave(event: DragEvent): void {
    if (event.currentTarget instanceof Node && event.relatedTarget instanceof Node &&
        event.currentTarget.contains(event.relatedTarget)) return;
    onDragLeave();
  }
  function move(action: () => void): void {
    closeMenu();
    action();
  }
</script>

<div class="project-group" class:is-away={place?.away} data-project-id={project.id} data-drop={dropSide}
  role="presentation" ondragover={dragOver} ondragleave={dragLeave} ondrop={onDrop}>
  <div class="project-row" class:is-current={project.current} class:is-dragging={dragging} class:is-open={menuOpen}
    bind:this={row} oncontextmenu={contextMenu} role="group" aria-label={project.name}>
    <button class="project-select" type="button"
      data-tooltip={place?.away ? place.tooltip : (project.path ?? project.name)}
      aria-label={waiting || place?.away
        ? [project.name, place?.tooltip, waiting && t("Awaiting a decision")].filter(Boolean).join(", ")
        : undefined}
      aria-expanded={expanded} aria-controls={tasksId} disabled={searching}
      {draggable} ondragstart={onDragStart} ondragend={onDragEnd} onclick={onToggle}>
      <span class="project-icon" class:waiting aria-hidden="true"><MorphIcon name={waiting ? "key" : expanded ? "folder-open" : "folder"} size={15} /></span>
      <span>{project.name}</span>
      {#if project.location === "server"}<span class="project-place" role="img" aria-label={t("On the server")} data-tooltip={t("On the server")}><Icon name="server" size={14} /></span>{/if}
      {#if place?.tag}<span class="project-computer" data-tooltip={place.tooltip}>{place.tag}</span>{/if}
      {#if project.age}
        <span class="project-time">{project.age}</span>
      {/if}
    </button>
    <button class="project-action project-new" type="button" aria-label={newTaskLabel}
      data-tooltip={newTaskLabel} onclick={() => onSelectProject?.(project)}>
      <Icon name="edit" size={14} />
    </button>
    <button class="project-action project-options" type="button" aria-label={t("Project options")}
      data-tooltip={menuOpen ? undefined : t("Project options")} bind:this={options}
      aria-haspopup="menu" aria-controls={menuOpen ? menuId : undefined} aria-expanded={menuOpen}
      onclick={() => menuOpen ? closeMenu() : showMenu(options)}
      onkeydown={(event) => {
        if (event.key !== "ArrowDown" && event.key !== "ArrowUp") return;
        event.preventDefault();
        showMenu(options, event.key === "ArrowUp");
      }}>
      <Icon name="more" size={14} />
    </button>
  </div>

  {#if menuOpen}
    <FloatingMenu id={menuId} role="menu" class="project-menu" anchor={options ?? null}
      label={t("Actions: {0}", [project.name])} menuOpener={opener} {menuFocus}
      width={260} maxHeight={346} preferred="below" align="end" onClose={() => menuOpen = false}>
      <div class="sidebar-action-list">
        {#if project.path}
          <p data-tooltip={project.path}>{project.path}</p>
          {#if !browser && !project.location}<button type="button" role="menuitem" tabindex="-1" onclick={() => {
            closeMenu();
            void revealPath(project.path!).catch((error) => toast.error(error instanceof Error ? error.message : String(error)));
          }}><Icon name="folder-open" size={16} />{t("Open in file manager")}</button>{/if}
          <button type="button" role="menuitem" tabindex="-1" onclick={() => { closeMenu(); void copyText(project.path!); }}>
            <Icon name="copy" size={16} />{t("Copy path")}
          </button>
        {/if}
        {#if onMoveUp}
          <button type="button" role="menuitem" tabindex="-1" onclick={() => move(onMoveUp!)}>
            <Icon name="arrow-up" size={16} />{t("Move up")}
          </button>
        {/if}
        {#if onMoveDown}
          <button type="button" role="menuitem" tabindex="-1" onclick={() => move(onMoveDown!)}>
            <Icon name="arrow-down" size={16} />{t("Move down")}
          </button>
        {/if}
        <button type="button" role="menuitem" tabindex="-1" aria-haspopup="dialog"
          onclick={() => { closeMenu(); onProjectTrust?.(project); }}>
          <Icon name="key" size={16} />{t("Change project trust")}
        </button>
        {#if !browser && !project.location}<hr />
        <button type="button" role="menuitem" tabindex="-1" onclick={() => { closeMenu(); onRemoveProject?.(project); }}>
          <Icon name="x" size={16} />{t("Remove from sidebar")}
        </button>{/if}
      </div>
    </FloatingMenu>
  {/if}
  {#if project.error}<p class="project-error" data-tooltip={project.error}>{project.error}</p>{/if}

  <SidebarChatDrawer id={tasksId} open={expanded} {searching}>
    {#if tasks.length}
      <div class="project-tasks">
        {#each visibleFamilies as family (family.task.id)}
          <TaskFamily
            {family}
            {searching}
            activeTask={project.current ? activeTask : ""}
            actions={project.current ?? true}
            onSelect={selectTask}
            onRename={onRenameTask}
            onDelete={onDeleteTask}
          />
        {/each}
        {#if !searching && (families.length > visibleFamilies.length || (families.length > initialLimit && limit > initialLimit))}
          <div class="task-pagination">
            {#if families.length > visibleFamilies.length}
              <button type="button" onclick={showMore}>{t("Show More")}</button>
            {/if}
            {#if limit > initialLimit}
              <button type="button" onclick={() => limit = initialLimit}>{t("Show Less")}</button>
            {/if}
          </div>
        {/if}
      </div>
    {/if}
  </SidebarChatDrawer>
</div>

<style>
  .project-group { position: relative; display: flow-root; }
  .project-group[data-drop]::after {
    position: absolute; inset-inline: 0; z-index: 1; height: 2px;
    border-radius: 1px; background: var(--primary); pointer-events: none; content: "";
  }
  .project-group[data-drop="before"]::after { top: 0; }
  .project-group[data-drop="after"]::after { bottom: 0; }
  .project-row.is-dragging { opacity: 0.55; }
  .project-group.is-away { opacity: 0.6; }
  .project-select > .project-computer { flex: 0 1000 auto; min-width: 28px; max-width: 88px; color: var(--muted); font-size: 12px; font-weight: 400; }
  .project-select { display: flex; align-items: center; flex: 1; gap: 8px; min-width: 0; height: 100%; padding: 0 8px; border-radius: calc(6px * var(--round)); color: inherit; background: transparent; border: 0; font: inherit; text-align: start; cursor: pointer; }
  .project-select[draggable="true"] { cursor: grab; }
  .project-select[draggable="true"]:active { cursor: grabbing; }
  .project-select :global(.icon) { flex: none; }
  .project-icon { display: grid; place-items: center; width: 16px; height: 16px; flex: none; color: var(--muted); }
  .project-select > .project-place { display: grid; place-items: center; flex: none; overflow: visible; color: var(--muted); }
  .project-icon.waiting { color: var(--warning); }
  .project-select > span { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .project-action { display: grid; place-items: center; width: max(28px, var(--control-sm-h)); height: max(28px, var(--control-sm-h)); flex: none; border: 0; border-radius: calc(6px * var(--round)); color: var(--muted); background: transparent; }
  .project-action, .project-select, .task-pagination button {
    transition: opacity var(--t-touch) var(--ease), color var(--t-touch) var(--ease),
      background-color var(--t-touch) var(--ease);
  }
  .project-action:focus-visible { transition: none; }
  @media (hover: hover) {
    .project-action { opacity: 0; pointer-events: none; }
    .project-row:hover .project-action,
    .project-row:has(:focus-visible) .project-action,
    .project-row.is-open .project-action {
      opacity: 1;
      pointer-events: auto;
    }
  }
  button:enabled:hover { background: var(--raised); color: var(--text); }
  button:focus-visible { outline: 2px solid var(--primary); outline-offset: -2px; }
  .project-error { margin: 4px 8px; color: var(--error); font-size: 12px; overflow-wrap: anywhere; }
  .project-row {
    display: flex;
    align-items: center;
    gap: 2px;
    width: 100%;
    height: max(var(--side-row-h, 30px), var(--control-sm-h));
    padding-inline: 0 4px;
    border-radius: calc(6px * var(--round));
    color: var(--text-2);
    font-size: 13px;
    font-weight: 500;
    text-align: left;
    transition:
      background 140ms var(--ease),
      color 140ms var(--ease);
  }

  .project-row.is-current {
    font-weight: 600;
    color: var(--text);
  }

  .project-time {
    margin-left: auto;
    color: var(--muted);
    font-size: 11.5px;
    font-weight: 400;
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
  }

  .project-tasks {
    --task-row-height: max(var(--side-row-h, 30px), var(--control-sm-h));
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: 1px;
    margin: 2px 0 4px 12px;
    padding-left: 8px;
    border-left: 1px solid var(--line);
  }

  .task-pagination {
    position: relative;
    display: flex;
    flex-wrap: wrap;
    gap: 2px 4px;
  }

  .task-pagination button {
    min-height: max(28px, var(--control-sm-h));
    padding-inline: 8px;
    border-radius: calc(6px * var(--round));
    color: var(--text-2);
    font-size: 13px;
  }
</style>
