<script lang="ts">
  import { untrack } from "svelte";
  import { phone } from "../../lib/phone.svelte";
  import Select from "../controls/Select.svelte";
  import type { MentionSpan } from "../../lib/composer/prompt-document";
  import type { MentionItem } from "../../lib/composer/types";
  import { t } from "../../lib/i18n.svelte";
  import { changedFields } from "../../lib/kanban/operations";
  import { supportsReasoning } from "../../lib/models/reasoning-support";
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
  import KanbanPullRequest from "./KanbanPullRequest.svelte";
  import PriorityTumbler from "./PriorityTumbler.svelte";
  import ProjectMetroSlider, { type MetroStation } from "./ProjectMetroSlider.svelte";

  type Fields = {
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
    milestone: string;
    pullRequest: KanbanCard["pullRequest"] | null;
  };

  interface Props {
    board: KanbanBoard;
    milestones: string[];
    card: KanbanCard | null;
    /** What a new task is already called when it comes from the quick field. */
    defaultTitle: string;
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
    /** An existing task gets only the fields changed here: the rest may have moved on since. */
    onSave: (data: Fields, changed: Partial<Fields>) => void;
    onDelete?: (() => void) | undefined;
    onDismiss: () => void;
  }

  let {
    board, milestones,
    card,
    defaultTitle,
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

  let milestone = $state("");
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
  let pullRequest = $state<KanbanCard["pullRequest"] | null>(null);

  $effect(() => {
    milestone = card?.milestone ?? "";
    title = card?.title ?? defaultTitle;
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
    pullRequest = card?.pullRequest ?? null;
    // Untracked: typing must not fill the form again.
    untrack(() => (opened = $state.snapshot(fields())));
  });

  let opened: Fields;
  let discarding = $state(false);

  function fields(): Fields {
    return {
      columnId,
      title: title.trim(),
      description,
      mentions,
      attachments: attachmentPaths,
      provider: provider || null,
      model: model || null,
      reasoning,
      variant: variant ?? null,
      projectPath: projectPath || null,
      priority, milestone, pullRequest,
    };
  }

  /** Escape and Back are not Cancel: typed text is asked about before it goes. */
  function dismiss(): void {
    if (Object.keys(changedFields(opened, fields())).length) discarding = true;
    else onDismiss();
  }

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
  const columnLabel = $derived(phone.current ? t("Move to") : t("Column"));

  function submit(event: SubmitEvent): void {
    event.preventDefault();
    const data = fields();
    if (data.title) onSave(data, changedFields(opened, data));
  }
</script>

<Dialog title={card ? t("Edit task") : t("New task")} onDismiss={dismiss}>
  <form id={formId} class="kb-modal-form" onsubmit={submit}>
    <input
      class="kb-title-input"
      bind:value={title}
      aria-label={t("Task title")}
      placeholder={t("What needs to be done?")}
      maxlength={160}
      required
    />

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
        const next = providers.find((entry) => entry.id === nextProvider)?.models[nextModel];
        if (!supportsReasoning(next, reasoning)) reasoning = "auto";
      }}
      onReasoningChange={(next) => (reasoning = next)}
      onVariantChange={(next) => (variant = next)}
    />

    <div class="kb-props">
      <span aria-hidden="true">{columnLabel}</span>
      {#if phone.current}
        <Select class="st-input" aria-label={columnLabel} value={columnId}
          options={board.columns.map((column) => ({ value: column.id, label: column.title }))}
          onchange={(value) => (columnId = value)} />
      {:else}
        <div class="kb-props-wide">
          <ColumnStagePicker
            columns={board.columns}
            cards={board.cards}
            currentCardId={card?.id ?? null}
            cardTitle={title}
            value={columnId}
            onChange={(next) => (columnId = next)}
          />
        </div>
      {/if}
      {#if milestones.length || milestone}
        <span aria-hidden="true">{t("Milestone")}</span>
        <Select class="st-input" aria-label={t("Milestone")} value={milestone}
          options={[{value:"",label:t("None")}, ...milestones.map(value => ({value,label:value}))]}
          onchange={value => milestone = value} />
      {/if}
      <span aria-hidden="true">{t("Priority")}</span>
      <PriorityTumbler value={priority} onChange={(next) => (priority = next)} />
      {#if stations.length > 1}
        <span aria-hidden="true">{t("Target project")}</span>
        <span class="kb-field-value" data-tooltip={activeStationLabel}>{activeStationLabel}</span>
        <div class="kb-props-wide">
          <ProjectMetroSlider {stations} value={projectPath} onChange={(next) => (projectPath = next)} />
        </div>
      {/if}
    </div>

    {#if card}<KanbanPullRequest bind:value={pullRequest} {projectPath} />{/if}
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

{#if discarding}
  <Dialog title={t("Discard your changes?")} onDismiss={() => (discarding = false)}>
    {#snippet actions()}
      <button class="st-btn st-btn--quiet" type="button" onclick={() => (discarding = false)}>{t("Keep editing")}</button>
      <button class="st-btn st-btn--danger" type="button" onclick={onDismiss}>{t("Discard changes")}</button>
    {/snippet}
  </Dialog>
{/if}
