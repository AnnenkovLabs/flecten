<script lang="ts">
  import { getContext, tick } from "svelte";
  import { type AtlasStore, atlasKey } from "../../../lib/atlas/store.svelte";
  import { flip } from "svelte/animate";
  import { placeMark } from "../../../lib/computers/status";
  import { computers } from "../../../lib/computers/store.svelte";
  import { flamewake } from "../../../lib/flamewake/store.svelte";
  import { i18n, t } from "../../../lib/i18n.svelte";
  import { useLines } from "../../../lib/lines/store.svelte";
  import { reducedMotion } from "../../../lib/media.svelte";
  import type { SettingsSectionId } from "../../../lib/settings/sections";
  import { chosenComputer, projectsOfComputer, readSidebarProjects, saveSidebarProjects, searchSidebarProjects } from "../../../lib/sidebar-projects";
  import { themeColorOverrides } from "../../../lib/theme.svelte";
  import { headSeat, listSeat, updateSeat } from "../../../lib/themes/flexure/guest.svelte";
  import { paletteOf, type Palette } from "../../../lib/themes/flexure/light";
  import { PLACE_ICON, PLACE_LIGHT, type PlaceId, visitPlace } from "../../../lib/themes/flexure/places";
  import { readFlexure, saveFlexure } from "../../../lib/themes/flexure/preferences";
  import { chatKey, type Seat, seatChats, type SeatRow } from "../../../lib/themes/flexure/seats";
  import { clock } from "../../../lib/themes/flexure/motion";
  import { StringEdge } from "../../../lib/themes/flexure/string";
  import type { Project } from "../../../lib/types";
  import SidebarComputers from "../../computers/SidebarComputers.svelte";
  import Icon from "../../Icon.svelte";
  import LinesList from "../../lines/LinesList.svelte";
  import SidebarUser from "../../SidebarUser.svelte";
  import TaskCard from "../../TaskCard.svelte";
  import TaskFamily from "../../TaskFamily.svelte";
  import FlexurePlaces, { type Place } from "./FlexurePlaces.svelte";
  import FlexureString from "./FlexureString.svelte";
  import ProjectTile from "./ProjectTile.svelte";
  import "../../sidebar-menu.css";

  interface Props {
    hidden: boolean;
    mode: "agent" | "ide" | "atlas";
    onModeChange: (mode: "agent" | "ide" | "atlas") => void;
    onToggle: () => void;
    projects: Project[];
    activeTask: string;
    /** The chat that is being opened right now. */
    opening: string | null;
    user: { name: string; initial: string };
    onRenameUser: (name: string) => void;
    onOpenSettings: (section?: SettingsSectionId) => void;
    onSelectTask: (id: string) => void;
    onNewTask: () => void;
    onRenameTask: (id: string, title: string) => void;
    onDeleteTask: (id: string) => void;
    onSelectProject: (project: Project, taskId?: string) => void;
    onRemoveProject: (project: Project) => void;
    onProjectTrust: (project: Project) => void;
    twinActive: boolean;
    onOpenTwin: () => void;
    kanbanActive: boolean;
    onOpenKanban: () => void;
    reviewActive: boolean;
    onOpenReview: () => void;
    linesActive: boolean;
    /** The file on screen in the IDE. */
    openFile: string | undefined;
  }

  let {
    hidden, mode, onModeChange, onToggle, projects, activeTask, opening, user, onRenameUser,
    onOpenSettings, onSelectTask, onNewTask, onRenameTask, onDeleteTask, onSelectProject,
    onRemoveProject, onProjectTrust, twinActive, onOpenTwin, kanbanActive, onOpenKanban,
    reviewActive, onOpenReview, linesActive, openFile,
  }: Props = $props();

  const lines = useLines();
  const atlas = getContext<AtlasStore>(atlasKey);
  const string = new StringEdge();
  const saved = readFlexure();
  let width = $state(saved.width);
  let recent = $state<PlaceId[]>(saved.recent);
  let folded = $state(saved.workFolded);
  let query = $state("");
  let finding = $state(false);
  let settledOpen = $state(saved.settledOpen);
  let page = $state(25);
  let marks = $state.raw(saved.marks);
  /** Moves on once a minute, so a chat goes to Settled on its own while the window is open. */
  let now = $state(Date.now());
  $effect(() => {
    const timer = setInterval(() => (now = Date.now()), 60_000);
    return () => clearInterval(timer);
  });
  let prefs = $state(readSidebarProjects());
  let search = $state<HTMLInputElement>();
  let sheet: HTMLElement;

  /* places */
  const current = $derived<PlaceId>(
    flamewake.open ? "flamewake" : kanbanActive ? "kanban" : mode !== "agent" ? mode
      : linesActive ? "lines" : twinActive ? "twin" : reviewActive ? "review" : "agent",
  );
  const places = $derived<Place[]>([
    { id: "agent", name: t("Agent"), open: () => onModeChange("agent") },
    { id: "ide", name: "IDE", open: () => onModeChange("ide") },
    { id: "atlas", name: t("Atlas"), open: () => onModeChange("atlas") },
    { id: "kanban", name: t("Kanban"), open: onOpenKanban },
    { id: "review", name: t("Code review"), open: onOpenReview },
    { id: "twin", name: "Twin", open: onOpenTwin },
    ...(lines ? [{ id: "lines" as const, name: t("Lines"), count: lines.data?.inbox.length ?? 0, open: () => void lines.enter() }] : []),
    ...(flamewake.status === "missing" ? [] : [{
      id: "flamewake" as const, name: t("Flamewake"), count: flamewake.fire === "needs" ? 1 : 0, open: () => void (flamewake.open = true),
    }]),
  ]);
  const shortcuts = $derived(recent.flatMap((id) => places.filter((place) => place.id === id)));

  $effect(() => {
    const next = visitPlace(recent, current);
    if (next[0] === recent[0]) return;
    recent = next;
    saveFlexure({ recent: next.filter((id) => id !== "agent") });
  });

  // Buttons, focus and links take the colour of the place; a colour the person chose stays theirs.
  $effect(() => {
    const root = document.documentElement.style;
    if (current === "agent") root.removeProperty("--place");
    else root.setProperty("--place", PLACE_LIGHT[current][3]);
    return () => root.removeProperty("--place");
  });

  function palette(id: PlaceId): Palette {
    const accent = id === "agent" ? themeColorOverrides("flexure").primary : undefined;
    return accent ? paletteOf(accent) : PLACE_LIGHT[id];
  }

  /* chats */
  const seats = new Map<string, Seat>();
  /** A chat of another project, from the press until its project is open. */
  let picked = $state<string | null>(null);
  let giveUp: ReturnType<typeof setTimeout> | undefined;
  const front = $derived(projects.find((project) => project.current));
  const active = $derived(picked ?? (front ? chatKey(front, opening ?? activeTask) : ""));
  const chosen = $derived(chosenComputer(prefs.computer, computers.list.map((computer) => computer.id)));
  const shown = $derived(searchSidebarProjects(projectsOfComputer(projects, chosen), query, i18n.locale));
  const searching = $derived(Boolean(query.trim()));
  const plan = $derived(seatChats(shown, seats, active, searching, marks, now));

  $effect(() => {
    if (picked && front && picked === chatKey(front, activeTask)) picked = null;
  });

  function select(project: Project, id: string): void {
    if (project.current) {
      picked = null;
      onSelectTask(id);
      return;
    }
    picked = chatKey(project, id);
    clearTimeout(giveUp);
    // The switch can be refused, for example with unsaved files: the pocket then goes back.
    giveUp = setTimeout(() => (picked = null), 8000);
    onSelectProject(project, id);
  }

  /** The row of what is open in a place with a list of its own. */
  const OPEN_ROW = { ide: ".tree-row.active", atlas: ".row.active, .link.is-active" } as const;

  $effect(() => {
    void [active, plan, settledOpen, folded, linesActive, mode, atlas.current, atlas.view, openFile];
    void tick().then(() => {
      const row = sheet?.querySelector<HTMLElement>(
        mode === "agent" ? '[data-task-active="true"], .lines-list [aria-current="page"]' : OPEN_ROW[mode],
      );
      const away = mode === "agent" && !row && plan.settled.some(({ project, family }) =>
        [family.task, ...family.led].some((task) => chatKey(project, task.id) === active));
      const shelf = away ? sheet?.querySelector(".settled") : row?.closest(".shelf.folded");
      const head = shelf?.querySelector<HTMLElement>(".shelf-head");
      const frame = head ? null : row?.closest<HTMLElement>(".chats, .shelf-rows, .tree, .at-scroll");
      string.hold(current === mode || current === "lines" || current === "kanban" ? (head ?? row ?? null) : null, frame ?? null);
    });
  });
  $effect(() => {
    string.fold.to = Number(folded);
    clock.wake();
  });

  function nameAt(y: number): string | undefined {
    for (const row of sheet.querySelectorAll<HTMLElement>(".task")) {
      const box = row.getBoundingClientRect();
      if (box.height && y >= box.top && y <= box.bottom) return row.querySelector(".task-title")?.textContent ?? undefined;
    }
    return undefined;
  }

  function fold(): void {
    folded = !folded;
    saveFlexure({ workFolded: folded });
  }

  function openSettled(): void {
    settledOpen = !settledOpen;
    page = 25;
    saveFlexure({ settledOpen });
  }

  /** shortcut: marks of deleted chats stay in the profile, about 80 bytes each; prune them when a list of all chats is at hand. */
  function mark(row: SeatRow, settled: boolean): void {
    marks = { ...marks, [row.key]: { settled, at: new Date().toISOString() } };
    now = Date.now();
    saveFlexure({ marks });
  }

  function find(open: boolean): void {
    finding = open;
    if (open) void tick().then(() => search?.focus());
    else query = "";
  }

  function searchKey(event: KeyboardEvent): void {
    if (event.isComposing) return;
    if (event.key === "Enter") {
      const row = [...plan.list, ...plan.work][0];
      if (!row) return;
      find(false);
      select(row.project, row.family.task.id);
    } else if (event.key === "Escape") {
      event.preventDefault();
      event.stopPropagation();
      find(false);
    }
  }

  const settle = $derived({ duration: reducedMotion.current ? 0 : 280 });

  function place(project: Project) {
    const computer = computers.find(project.location);
    return computer && placeMark(computer, computers.activity(computer.id), !chosen);
  }

  function note({ project, sign, family }: SeatRow): string {
    if (sign === "need") return t("Awaiting a decision");
    if (family.task.status === "error") return t("error");
    return project.projectRoot === null ? t("Without a project") : project.name;
  }
</script>

{#snippet chat(row: SeatRow, settled = false)}
  {#snippet tile()}
    <ProjectTile project={row.project} onNewTask={(project) => onSelectProject(project)} {onProjectTrust} {onRemoveProject} />
  {/snippet}
  <TaskFamily family={row.family} {searching} place={place(row.project)}
    activeTask={active.startsWith(`${row.project.id}/`) ? active.slice(row.project.id.length + 1) : ""}
    actions={row.project.current ?? false}
    onSelect={(id) => select(row.project, id)} onRename={onRenameTask} onDelete={onDeleteTask}
    look={{
      instant: true, tile, note: note(row), attach: string.row(row.sign),
      ...(row.sign === "rest" || row.sign === "fresh" ? { action: {
        label: t(settled ? "Return to the list" : "Settle"), icon: settled ? "undo" as const : "check" as const,
        run: () => mark(row, !settled),
      } } : {}),
      tone: row.sign === "need" ? "need" : row.family.task.status === "error" ? "error" : undefined,
    }} />
{/snippet}

<FlexureString {string} {width} collapsed={hidden} {nameAt} {onToggle} onResize={(next) => (width = next)} />
<aside class="flexure-side" class:collapsed={hidden} inert={hidden} bind:this={sheet} aria-label={t("Projects and tasks")}>
  <FlexurePlaces {places} {current} {palette}>
    <input class="find" class:open={finding} bind:this={search} bind:value={query} type="text" spellcheck="false"
      tabindex={finding ? 0 : -1} aria-hidden={!finding} aria-label={t("Search tasks")} onkeydown={searchKey}
      onblur={() => { if (!query) finding = false; }} />
    {#if mode === "ide"}
      <div class="head-guest" {@attach headSeat.offer}></div>
    {:else if mode === "atlas"}
      <button type="button" aria-label={t("Search")} data-tooltip={t("Search")} onclick={() => (atlas.searching = true)}><Icon name="search" size={17} /></button>
      <button type="button" aria-label={t("New page")} data-tooltip={t("New page")} onclick={() => void atlas.draft({})}><Icon name="edit" size={17} /></button>
    {:else if !linesActive}
      <button type="button" aria-label={t("Search tasks")} aria-pressed={finding} data-tooltip={t("Search tasks")}
        onpointerdown={(event) => event.preventDefault()} onclick={() => find(!finding)}><Icon name={finding ? "x" : "search"} size={17} /></button>
      <button type="button" aria-label={t("New task")} data-tooltip={t("New task")} onclick={onNewTask}><Icon name="edit" size={17} /></button>
    {/if}
  </FlexurePlaces>

  <div class="guest" class:atlas={mode === "atlas"} data-mode={mode} hidden={mode === "agent"} {@attach listSeat.offer} {@attach string.list}></div>
  {#if mode !== "agent"}
    <!-- The place brings its own list. -->
  {:else if linesActive}
    <div class="chats is-lines" {@attach string.list}><LinesList /></div>
  {:else}
    {#if computers.any}
      <SidebarComputers {chosen} {onOpenSettings} onChoose={(id) => { prefs.computer = id; saveSidebarProjects(prefs); }} />
    {/if}
    <div class="chats" {@attach string.list}>
      {#each plan.list as row (row.key)}
        <div class="seat" data-sign={row.sign} animate:flip={settle}>{@render chat(row)}</div>
      {:else}
        {#if searching && !plan.work.length}<p class="none" role="status">{t("No results")}</p>{/if}
      {/each}
    </div>
    {#if plan.work.length}
      <section class="shelf work" class:folded {@attach string.group}>
        <button class="shelf-head" type="button" aria-expanded={!folded} onclick={fold}>
          <span class="turn"><Icon name="chevron-down" size={15} /></span>{t("At work")}<span class="number">{plan.work.length}</span>
        </button>
        <div class="shelf-rows" inert={folded}>
          <div>
            {#each plan.work as row (row.key)}<div class="seat" data-sign="work" animate:flip={settle}>{@render chat(row)}</div>{/each}
          </div>
        </div>
      </section>
    {/if}
    {#if plan.settled.length}
      <section class="shelf settled" class:folded={!settledOpen}>
        <button class="shelf-head" type="button" aria-expanded={settledOpen} onclick={openSettled}>
          <span class="turn"><Icon name="chevron-down" size={15} /></span>{t("Settled")}<span class="number">{plan.settled.length}</span>
        </button>
        <div class="shelf-rows" inert={!settledOpen} {@attach string.wake}>
          <div>
            {#if settledOpen}
              {#each plan.settled.slice(0, page) as row (row.key)}<div class="seat" data-sign="rest">{@render chat(row, true)}</div>{/each}
              {#if plan.settled.length > page}<button class="more" type="button" onclick={() => (page += 25)}>{t("Show more")}</button>{/if}
            {/if}
          </div>
        </div>
      </section>
    {/if}
  {/if}

  <div class="update-guest" {@attach updateSeat.offer}></div>

  <div class="foot">
    {#each shortcuts as entry (entry.id)}
      <button type="button" class="shortcut" aria-label={entry.name} data-tooltip={entry.name} aria-current={entry.id === current ? "page" : undefined}
        onclick={() => (entry.id === current ? onModeChange("agent") : entry.open())}><Icon name={PLACE_ICON[entry.id]} size={16} /></button>
    {/each}
    <SidebarUser hidden={hidden} {user} onRename={onRenameUser} onOpenSettings={() => onOpenSettings()} />
  </div>
</aside>
<TaskCard />
