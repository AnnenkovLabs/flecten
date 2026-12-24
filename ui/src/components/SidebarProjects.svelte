<script lang="ts">
  import { onMount, tick } from "svelte";
  import { placeMark } from "../lib/computers/status";
  import { computers } from "../lib/computers/store.svelte";
  import { i18n, t } from "../lib/i18n.svelte";
  import type { SettingsSectionId } from "../lib/settings/sections";
  import { chosenComputer, orderSidebarFolders, projectsOfComputer, readSidebarProjects, saveSidebarProjects, searchSidebarProjects, searchSidebarTasks } from "../lib/sidebar-projects";
  import type { Project } from "../lib/types";
  import SidebarComputers from "./computers/SidebarComputers.svelte";
  import Icon from "./Icon.svelte";
  import ProjectGroup from "./ProjectGroup.svelte";
  import SidebarChatDrawer from "./SidebarChatDrawer.svelte";
  import TaskCard from "./TaskCard.svelte";
  import TaskFamily from "./TaskFamily.svelte";
  import { familyWaits, taskFamilies } from "../lib/task-families";

  interface Props {
    projects: Project[];
    activeTask: string;
    query: string;
    hidden: boolean;
    onSelectTask: (id: string) => void;
    onRenameTask: (id: string, title: string) => void;
    onDeleteTask: (id: string) => void;
    onSelectProject?: ((project: Project, taskId?: string) => void) | undefined;
    onRemoveProject?: ((project: Project) => void) | undefined;
    onProjectTrust?: ((project: Project) => void) | undefined;
    onOpenSettings: (section: SettingsSectionId) => void;
  }
  let { projects, activeTask, query, hidden, onOpenSettings, ...actions }: Props = $props();

  let prefs = $state(readSidebarProjects());
  let dragging = $state<string | null>(null);
  let drop = $state<{ id: string; after: boolean } | null>(null);

  const chosen = $derived(chosenComputer(prefs.computer, computers.list.map((computer) => computer.id)));
  const ordered = $derived(orderSidebarFolders(projects, prefs.order));
  const folders = $derived(projectsOfComputer(ordered, chosen));
  const searching = $derived(Boolean(query.trim()));
  const visible = $derived(searchSidebarProjects(folders, query, i18n.locale));
  const standalone = $derived.by(() => {
    const needle = query.trim().toLocaleLowerCase(i18n.locale);
    const loose = projectsOfComputer(projects.filter((project) => project.projectRoot === null), chosen);
    const rows = loose.flatMap((project) =>
      taskFamilies(searchSidebarTasks(project.tasks ?? [], needle, i18n.locale))
        .map((family) => ({ project, family })));
    // One computer keeps its own order; chats of several are merged by time.
    return loose.length > 1
      ? rows.sort((a, b) => (b.family.task.updatedAt ?? "").localeCompare(a.family.task.updatedAt ?? ""))
      : rows;
  });
  const canReorder = $derived(!searching && folders.length > 1);
  const standaloneId = $props.id();
  const standaloneExpanded = $derived(searching || !prefs.standaloneCollapsed);
  const waiting = $derived(!standaloneExpanded && standalone.some(({ family }) => familyWaits(family)));

  function mark(project: Project) {
    const computer = computers.find(project.location);
    return computer && placeMark(computer, computers.activity(computer.id), !chosen);
  }

  function chooseComputer(id: string): void {
    prefs.computer = id;
    saveSidebarProjects(prefs);
  }

  function toggleStandalone(): void {
    prefs.standaloneCollapsed = !prefs.standaloneCollapsed;
    saveSidebarProjects(prefs);
  }

  function selectStandalone(project: Project, id: string): void {
    if (!project.current && actions.onSelectProject) actions.onSelectProject(project, id);
    else actions.onSelectTask(id);
  }

  function toggle(id: string): void {
    prefs.collapsed = prefs.collapsed.includes(id)
      ? prefs.collapsed.filter((value) => value !== id)
      : [...prefs.collapsed, id];
    saveSidebarProjects(prefs);
  }

  function move(id: string, target: string, after: boolean): void {
    if (id === target) return;
    // The whole order, so that folders hidden by the computer filter keep their places.
    const order = ordered.map((project) => project.id);
    const from = order.indexOf(id);
    if (from < 0 || !order.includes(target)) return;
    order.splice(from, 1);
    order.splice(order.indexOf(target) + Number(after), 0, id);
    if (ordered.every((project, index) => project.id === order[index])) return;
    prefs.order = order;
    saveSidebarProjects(prefs);
  }

  function startDrag(event: DragEvent, id: string): void {
    if (!event.dataTransfer || !canReorder) return;
    event.dataTransfer.effectAllowed = "move";
    event.dataTransfer.setData("application/x-flecten-project", "move");
    dragging = id;
  }

  function endDrag(): void {
    dragging = null;
    drop = null;
  }

  function hover(event: DragEvent, id: string, after: boolean): void {
    if (!dragging || dragging === id || !event.dataTransfer) return;
    event.preventDefault();
    event.dataTransfer.dropEffect = "move";
    if (drop?.id !== id || drop.after !== after) drop = { id, after };
  }

  function finishDrag(event: DragEvent, id: string): void {
    if (dragging && drop?.id === id) {
      event.preventDefault();
      move(dragging, id, drop.after);
    }
    endDrag();
  }

  let projectsPane: HTMLDivElement;
  let projectsList: HTMLDivElement;
  let gooReady = $state(false);
  let gooTop = $state(0);
  let gooLeft = $state(10);
  let gooWidth = $state(0);
  let gooHeight = $state(34);

  function measure(): void {
    const active = !hidden && projectsPane?.querySelector<HTMLElement>("[data-task-active='true']");
    if (!active) {
      gooReady = false;
      return;
    }
    // The selection follows the row's final layout, not its animated transform.
    let top = 0;
    let left = 0;
    for (let row: HTMLElement | null = active; row && row !== projectsPane;) {
      top += row.offsetTop;
      left += row.offsetLeft;
      row = row.offsetParent instanceof HTMLElement ? row.offsetParent : null;
    }
    gooTop = top;
    gooLeft = left;
    gooWidth = active.offsetWidth;
    gooHeight = active.offsetHeight;
    if (!gooReady) requestAnimationFrame(() => (gooReady = active.isConnected && !hidden));
  }

  $effect(() => {
    activeTask;
    visible;
    standalone;
    prefs.collapsed;
    standaloneExpanded;
    hidden;
    void tick().then(measure);
  });

  onMount(() => {
    const observer = new ResizeObserver(measure);
    observer.observe(projectsPane);
    observer.observe(projectsList);
    return () => observer.disconnect();
  });
</script>

<div class="side-scope">
{#if computers.any}
  <SidebarComputers {chosen} onChoose={chooseComputer} {onOpenSettings} />
{/if}
<div class="side-projects" bind:this={projectsPane}>
  <span
    class="task-goo"
    class:is-ready={gooReady}
    aria-hidden="true"
    style={`--goo-top: ${gooTop}px; --goo-left: ${gooLeft}px; --goo-width: ${gooWidth}px; --goo-height: ${gooHeight}px`}
  >
    <span class="task-goo-trail"></span>
    <span class="task-goo-pill"></span>
  </span>
  <div bind:this={projectsList}>
    {#each visible as project, index (project.id)}
      {@const before = canReorder ? folders[index - 1] : undefined}
      {@const after = canReorder ? folders[index + 1] : undefined}
      <ProjectGroup
        {project}
        place={mark(project)}
        {activeTask}
        {...actions}
        expanded={searching || !prefs.collapsed.includes(project.id)}
        {searching}
        onToggle={() => toggle(project.id)}
        draggable={canReorder}
        dragging={dragging === project.id}
        dropSide={drop?.id === project.id ? (drop.after ? "after" : "before") : undefined}
        onDragStart={(event) => startDrag(event, project.id)}
        onDragEnd={endDrag}
        onDragOver={(event, after) => { if (canReorder) hover(event, project.id, after); }}
        onDragLeave={() => { if (drop?.id === project.id) drop = null; }}
        onDrop={(event) => finishDrag(event, project.id)}
        onMoveUp={before && (() => move(project.id, before.id, false))}
        onMoveDown={after && (() => move(project.id, after.id, true))}
      />
    {/each}
    {#if standalone.length}
      <div class="standalone-section" class:after-folders={visible.length > 0}>
        <button
          class="standalone-toggle"
          class:waiting
          aria-label={waiting ? `${t("Separate chats")}, ${t("Awaiting a decision")}` : undefined}
          type="button"
          aria-expanded={standaloneExpanded}
          aria-controls={standaloneId}
          disabled={searching}
          onclick={toggleStandalone}
        >
          <span>{t("Separate chats")}</span>
          <Icon name={waiting ? "key" : "chevron-right"} size={14} />
        </button>
        <SidebarChatDrawer id={standaloneId} open={standaloneExpanded} {searching}>
          <div class="standalone-tasks">
            {#each standalone as { project, family } (`${project.id}/${family.task.id}`)}
              <TaskFamily
                {family}
                {searching}
                place={mark(project)}
                activeTask={project.current ? activeTask : ""}
                actions={Boolean(project.current)}
                onSelect={(id) => selectStandalone(project, id)}
                onRename={actions.onRenameTask}
                onDelete={actions.onDeleteTask}
              />
            {/each}
          </div>
        </SidebarChatDrawer>
      </div>
    {:else if searching && !visible.length}
      <p class="side-empty" role="status">{t("No results")}</p>
    {/if}
  </div>
</div>
</div>
<TaskCard />

<style>
  .side-scope {
    display: flex;
    flex: 1;
    flex-direction: column;
    gap: 4px;
    min-height: 0;
  }

  .side-projects {
    position: relative;
    flex: 1;
    min-height: 0;
    padding: 8px 6px;
    border-radius: var(--side-well-radius, calc(12px * var(--round)));
    background: var(--side-well-deep, #090909);
    box-shadow: var(
      --side-well-deep-shadow,
      inset 0 3px 8px rgba(0, 0, 0, 0.52),
      inset 0 0 0 1px rgba(0, 0, 0, 0.48),
      0 1px 0 rgba(240, 239, 237, 0.042)
    );
    overflow-y: auto;
    overflow-x: hidden;
  }

  .side-empty {
    padding: 12px 10px;
    color: var(--muted);
    font-size: 12.5px;
    line-height: 1.4;
    text-wrap: pretty;
  }

  .standalone-section.after-folders { margin-block-start: var(--space-6); }

  .standalone-toggle {
    position: relative;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-2);
    width: 100%;
    min-height: max(var(--side-row-h), var(--control-h));
    padding-inline: var(--space-2);
    border-radius: calc(6px * var(--round));
    color: var(--text-2);
    font-size: 13px;
    font-weight: 600;
    text-align: start;
  }

  .standalone-toggle:enabled:hover { background: var(--raised); color: var(--text); }
  .standalone-toggle:focus-visible { outline: 2px solid var(--primary); outline-offset: -2px; }
  .standalone-toggle :global(.icon) {
    flex: none;
    color: var(--muted);
    transition: rotate var(--t-touch) var(--ease);
  }
  .standalone-toggle.waiting :global(.icon) { color: var(--warning); }
  .standalone-toggle[aria-expanded="true"] :global(.icon) { rotate: 90deg; }
  .standalone-tasks { --task-row-height: max(var(--side-row-h), var(--control-sm-h)); }

  .task-goo {
    position: absolute;
    inset: 0;
    z-index: 0;
    opacity: 0;
    pointer-events: none;
    filter: url(#goo);
    transition: opacity 220ms var(--ease);
  }

  .task-goo.is-ready {
    opacity: 1;
  }

  .side-projects:has(:global([data-chat-reveal] [data-task-active="true"])) .task-goo {
    opacity: 0;
  }

  .task-goo:not(.is-ready) .task-goo-pill,
  .task-goo:not(.is-ready) .task-goo-trail {
    transition: none;
  }

  .task-goo-pill,
  .task-goo-trail {
    position: absolute;
    top: 0;
    left: 0;
    width: var(--goo-width);
    height: var(--goo-height);
    translate: var(--goo-left) var(--goo-top);
    border-radius: calc(7px * var(--round));
    background: var(--raised);
    transition: translate 200ms var(--ease);
  }

  .task-goo-trail {
    transition: translate 260ms var(--ease);
  }
</style>
