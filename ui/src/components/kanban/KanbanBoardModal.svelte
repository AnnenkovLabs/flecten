<script lang="ts">
  import { navigateChoice } from "../../lib/kanban/selection";
  import { t } from "../../lib/i18n.svelte";
  import {
    defaultColumns,
    makeId,
    type BoardScope,
    type KanbanBoard,
    type KanbanColumn,
  } from "../../lib/kanban/types";
  import type { Project } from "../../lib/types";
  import Dialog from "../Dialog.svelte";
  import Icon from "../Icon.svelte";
  import ProjectMetroSlider, { type MetroStation } from "./ProjectMetroSlider.svelte";

  interface Props {
    board: KanbanBoard | null;
    projects: Project[];
    canDelete: boolean;
    onSave: (data: { name: string; scope: BoardScope; columns: KanbanColumn[] }) => void;
    onDelete?: (() => void) | undefined;
    onDismiss: () => void;
  }

  let { board, projects, canDelete, onSave, onDelete, onDismiss }: Props = $props();

  const formId = $props.id();
  const folderProjects = $derived(projects.filter((p) => p.projectRoot !== null && Boolean(p.path)));
  const projectStations = $derived<MetroStation[]>(
    folderProjects.map((project) => ({
      value: project.path ?? "",
      label: project.name,
      tooltip: project.path ?? project.name,
    })),
  );

  let name = $state("");
  let scopeKind = $state<BoardScope["kind"]>("all");
  let singlePath = $state("");
  let selectedPaths = $state<string[]>([]);
  let columns = $state<KanbanColumn[]>([]);
  let newColumnTitle = $state("");

  $effect(() => {
    name = board?.name ?? "";
    scopeKind = board?.scope.kind ?? "all";
    singlePath =
      board?.scope.kind === "project"
        ? board.scope.path
        : (folderProjects.find((p) => p.current)?.path ?? folderProjects[0]?.path ?? "");
    selectedPaths =
      board?.scope.kind === "projects"
        ? [...board.scope.paths]
        : folderProjects.filter((p) => p.current && p.path).map((p) => p.path as string);
    columns = board
      ? board.columns.map((c) => ({ ...c }))
      : defaultColumns({
          backlog: t("Backlog"),
          active: t("In Progress"),
          review: t("Review"),
          done: t("Done"),
        });
  });

  function togglePath(path: string): void {
    selectedPaths = selectedPaths.includes(path)
      ? selectedPaths.filter((p) => p !== path)
      : [...selectedPaths, path];
  }

  function addColumn(): void {
    const clean = newColumnTitle.trim();
    if (!clean) return;
    columns = [...columns, { id: makeId("col"), title: clean, role: "custom" }];
    newColumnTitle = "";
  }

  function removeColumn(id: string): void {
    if (columns.length <= 1) return;
    columns = columns.filter((c) => c.id !== id);
  }

  const canSave = $derived(
    Boolean(name.trim()) && columns.length > 0 && columns.every((column) => column.title.trim()) &&
    (scopeKind === "all" || (scopeKind === "project" ? Boolean(singlePath) : selectedPaths.length > 0)),
  );

  function submit(event: SubmitEvent): void {
    event.preventDefault();
    const cleanName = name.trim();
    if (!canSave) return;
    const scope: BoardScope =
      scopeKind === "project" && singlePath
        ? { kind: "project", path: singlePath }
        : scopeKind === "projects"
          ? { kind: "projects", paths: selectedPaths }
          : { kind: "all" };
    onSave({ name: cleanName, scope, columns: columns.map((c) => ({ ...c, title: c.title.trim() })) });
  }
</script>

<Dialog title={board ? t("Board settings") : t("New Kanban board")} {onDismiss}>
  <form id={formId} class="kb-modal-form" onsubmit={submit}>
    <label class="st-field">
      <span class="st-label">{t("Board name")}</span>
      <input
        class="st-input"
        bind:value={name}
        placeholder={t("e.g. Core features, Release v1.0")}
        maxlength={80}
        required
      />
    </label>

    <div class="st-field">
      <span class="st-label">{t("Projects on this board")}</span>
      <div class="kb-scope-tabs" role="radiogroup" aria-label={t("Projects on this board")}>
        <button
          type="button"
          class="kb-scope-opt"
          role="radio"
          aria-checked={scopeKind === "all"}
          tabindex={scopeKind === "all" ? 0 : -1}
          onkeydown={navigateChoice}
          class:is-selected={scopeKind === "all"}
          onclick={() => (scopeKind = "all")}
        >
          {t("All projects")}
        </button>
        <button
          type="button"
          class="kb-scope-opt"
          role="radio"
          aria-checked={scopeKind === "project"}
          tabindex={scopeKind === "project" ? 0 : -1}
          onkeydown={navigateChoice}
          class:is-selected={scopeKind === "project"}
          disabled={folderProjects.length === 0}
          onclick={() => (scopeKind = "project")}
        >
          {t("One project")}
        </button>
        <button
          type="button"
          class="kb-scope-opt"
          role="radio"
          aria-checked={scopeKind === "projects"}
          tabindex={scopeKind === "projects" ? 0 : -1}
          onkeydown={navigateChoice}
          class:is-selected={scopeKind === "projects"}
          disabled={folderProjects.length === 0}
          onclick={() => (scopeKind = "projects")}
        >
          {t("Selected projects")}
        </button>
      </div>
    </div>

    {#if scopeKind === "project" && projectStations.length > 0}
      <div class="st-field">
        <span class="st-label">{t("Project")}</span>
        <ProjectMetroSlider
          stations={projectStations}
          value={singlePath}
          label={t("Project")}
          onChange={(next) => (singlePath = next)}
        />
      </div>
    {:else if scopeKind === "projects" && folderProjects.length > 0}
      <div class="kb-chip-rail" role="group" aria-label={t("Selected projects")}>
        {#each folderProjects as project (project.id)}
          {@const path = project.path ?? ""}
          {@const active = selectedPaths.includes(path)}
          <button
            type="button"
            class="kb-project-chip"
            class:is-selected={active}
            aria-pressed={active}
            data-tooltip={project.path ?? project.name}
            onclick={() => togglePath(path)}
          >
            <span class="kb-project-chip-dot" aria-hidden="true"></span>
            <span>{project.name}</span>
          </button>
        {/each}
      </div>
    {/if}

    <div class="st-field">
      <span class="st-label">{t("Columns")}</span>
      <div class="kb-cols-box">
        {#each columns as col (col.id)}
          <div class="kb-col-editor-row">
            <span class="kb-col-dot role-{col.role}" aria-hidden="true"></span>
            <input
              class="st-input"
              bind:value={col.title}
              maxlength={60}
              aria-label={t("Column name")}
              required
            />
            <button
              class="kb-icon-btn is-danger"
              type="button"
              disabled={columns.length <= 1}
              aria-label={t("Remove column")}
              onclick={() => removeColumn(col.id)}
            >
              <Icon name="trash" size={14} />
            </button>
          </div>
        {/each}
        <div class="kb-col-editor-row">
          <input
            class="st-input"
            bind:value={newColumnTitle}
            aria-label={t("Add column")}
            placeholder={t("Add column")}
            maxlength={60}
            onkeydown={(e) => {
              if (e.key === "Enter" && !e.isComposing) {
                e.preventDefault();
                addColumn();
              }
            }}
          />
          <button class="kb-btn" type="button" disabled={!newColumnTitle.trim()} onclick={addColumn}>
            <Icon name="plus" size={14} />
            <span>{t("Add")}</span>
          </button>
        </div>
      </div>
    </div>
  </form>

  {#snippet actions()}
    <div class="kb-modal-spacer">
      {#if board && canDelete && onDelete}
        <button class="kb-btn kb-btn--danger" type="button" aria-haspopup="dialog" onclick={onDelete}>{t("Delete board")}</button>
      {/if}
    </div>
    <button class="st-btn st-btn--quiet" type="button" onclick={onDismiss}>{t("Cancel")}</button>
    <button class="st-btn st-btn--primary" type="submit" form={formId} disabled={!canSave}>
      {board ? t("Save") : t("Create board")}
    </button>
  {/snippet}
</Dialog>
