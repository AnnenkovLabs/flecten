<script lang="ts">
  import type { MentionSpan } from "../../lib/composer/prompt-document";
  import type { MentionItem } from "../../lib/composer/types";
  import { t } from "../../lib/i18n.svelte";
  import {
    boardProjects,
    projectLabelForPath,
    type KanbanBoard,
    type KanbanCard,
    type KanbanPriority,
  } from "../../lib/kanban/types";
  import type { Project, ProviderInfo, ReasoningChoice } from "../../lib/types";
  import Dialog from "../Dialog.svelte";
  import Icon from "../Icon.svelte";
  import ColumnStagePicker from "./ColumnStagePicker.svelte";
  import KanbanPromptBox from "./KanbanPromptBox.svelte";
  import PriorityTumbler from "./PriorityTumbler.svelte";
  import ProjectMetroSlider, { type MetroStation } from "./ProjectMetroSlider.svelte";

  interface Props {
    board: KanbanBoard;
    card: KanbanCard | null;
    defaultColumnId: string;
    defaultProjectPath: string | null;
    projects: Project[];
    providers: ProviderInfo[];
    defaultProvider: string;
    defaultModel: string;
    defaultReasoning: ReasoningChoice;
    defaultVariant: string | undefined;
    files: string[];
    contexts: MentionItem[];
    onRequestFiles: () => void;
    onSave: (data: {
      columnId: string;
      title: string;
      description: string;
      mentions: MentionSpan[];
      attachments: string[];
      provider: string | null;
      model: string | null;
      reasoning: ReasoningChoice | null;
      variant: string | null;
      projectPath: string | null;
      priority: KanbanPriority;
    }) => void;
    onDelete?: (() => void) | undefined;
    onDismiss: () => void;
  }

  let {
    board,
    card,
    defaultColumnId,
    defaultProjectPath,
    projects,
    providers,
    defaultProvider,
    defaultModel,
    defaultReasoning,
    defaultVariant,
    files,
    contexts,
    onRequestFiles,
    onSave,
    onDelete,
    onDismiss,
  }: Props = $props();

  const formId = $props.id();
  const allowedProjects = $derived(
    boardProjects(board, projects).filter((p) => p.projectRoot !== null && Boolean(p.path)),
  );

  let title = $state("");
  let description = $state("");
  let mentions = $state<MentionSpan[]>([]);
  let attachmentPaths = $state<string[]>([]);
  let columnId = $state("");
  let projectPath = $state("");
  let priority = $state<KanbanPriority>("normal");
  let provider = $state("");
  let model = $state("");
  let reasoning = $state<ReasoningChoice>("auto");
  let variant = $state<string | undefined>(undefined);

  $effect(() => {
    title = card?.title ?? "";
    description = card?.description ?? "";
    mentions = card?.mentions ? card.mentions.map((m) => ({ ...m })) : [];
    attachmentPaths = card?.attachments ? [...card.attachments] : [];
    columnId = card?.columnId ?? defaultColumnId;
    projectPath = card ? (card.projectPath ?? "") : (defaultProjectPath ?? "");
    priority = card?.priority ?? "normal";
    provider = card?.provider ?? defaultProvider;
    model = card?.model ?? defaultModel;
    reasoning = card?.reasoning ?? defaultReasoning;
    variant = card?.variant ?? defaultVariant;
  });

  const stations = $derived.by((): MetroStation[] => {
    const list: MetroStation[] = [
      { value: "", label: t("Standalone chat"), tooltip: t("Standalone chat") },
      ...allowedProjects.map((project) => ({
        value: project.path ?? "",
        label: project.name,
        tooltip: project.path ?? project.name,
      })),
    ];
    if (projectPath && !list.some((s) => s.value === projectPath)) {
      list.push({
        value: projectPath,
        label: projectLabelForPath(projectPath, projects) ?? projectPath,
        tooltip: projectPath,
      });
    }
    return list;
  });

  const activeStationLabel = $derived(
    stations.find((s) => s.value === projectPath)?.label ?? t("Standalone chat"),
  );

  function submit(event: SubmitEvent): void {
    event.preventDefault();
    const cleanTitle = title.trim();
    if (!cleanTitle) return;
    onSave({
      columnId,
      title: cleanTitle,
      description: description.trim(),
      mentions,
      attachments: attachmentPaths,
      provider: provider || null,
      model: model || null,
      reasoning,
      variant: variant ?? null,
      projectPath: projectPath || null,
      priority,
    });
  }
</script>

<Dialog title={card ? t("Edit task") : t("New task")} {onDismiss}>
  <form id={formId} class="kb-modal-form" onsubmit={submit}>
    <label class="st-field">
      <span class="st-label">{t("Task title")}</span>
      <input
        class="st-input"
        bind:value={title}
        placeholder={t("What needs to be done?")}
        maxlength={160}
        required
      />
    </label>

    <div class="st-field">
      <span class="st-label">{t("Description")}</span>
      <KanbanPromptBox
        bind:value={description}
        bind:mentions
        bind:attachmentPaths
        {providers}
        {provider}
        {model}
        {reasoning}
        {variant}
        {files}
        {contexts}
        placeholder={t("Notes, details, or context for this task")}
        {onRequestFiles}
        onModelSelect={(nextProvider, nextModel) => {
          provider = nextProvider;
          model = nextModel;
          variant = undefined;
        }}
        onReasoningChange={(next) => (reasoning = next)}
        onVariantChange={(next) => (variant = next)}
      />
    </div>

    <div class="st-field">
      <span class="st-label">{t("Column")}</span>
      <ColumnStagePicker
        columns={board.columns}
        cards={board.cards}
        currentCardId={card?.id ?? null}
        cardTitle={title}
        value={columnId}
        onChange={(next) => (columnId = next)}
      />
    </div>

    <div class="st-field">
      <span class="st-label">{t("Priority")}</span>
      <PriorityTumbler value={priority} onChange={(next) => (priority = next)} />
    </div>

    <div class="st-field">
      <div class="kb-field-head">
        <span class="st-label">{t("Target project")}</span>
        <span class="kb-field-value" data-tooltip={activeStationLabel}>{activeStationLabel}</span>
      </div>
      <ProjectMetroSlider
        {stations}
        value={projectPath}
        onChange={(next) => (projectPath = next)}
      />
    </div>
  </form>

  {#snippet actions()}
    <div class="kb-modal-spacer">
      {#if card && onDelete}
        <button
          class="kb-icon-btn is-danger"
          type="button"
          aria-label={t("Delete")}
          aria-haspopup="dialog"
          data-tooltip={t("Delete")}
          onclick={onDelete}
        >
          <Icon name="trash" size={15} />
        </button>
      {/if}
    </div>
    <button class="st-btn st-btn--quiet" type="button" onclick={onDismiss}>{t("Cancel")}</button>
    <button class="st-btn st-btn--primary" type="submit" form={formId} disabled={!title.trim()}>
      {t("Save")}
    </button>
  {/snippet}
</Dialog>
