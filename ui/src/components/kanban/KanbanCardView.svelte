<script lang="ts">
  import { t } from "../../lib/i18n.svelte";
  import { projectLabelForPath, type KanbanCard } from "../../lib/kanban/types";
  import { modelLabel } from "../../lib/models/choice";
  import { REASONING_LABELS } from "../../lib/settings-utils";
  import type { Project, ProviderInfo, TaskStatusKind } from "../../lib/types";
  import Icon from "../Icon.svelte";
  import ModelGlyph from "../ModelGlyph.svelte";
  import PullRequestChip from "./PullRequestChip.svelte";

  interface Props {
    card: KanbanCard;
    projects: Project[];
    providers: ProviderInfo[];
    showProject: boolean;
    sessionStatus: TaskStatusKind | null;
    dragging?: boolean;
    lifted?: boolean;
    dropBefore?: boolean;
    dropAfter?: boolean;
    onEdit?: () => void;
    onOpenChat?: () => void;
    onDelete?: () => void;
  }

  let {
    card,
    projects,
    providers,
    showProject,
    sessionStatus,
    dragging = false,
    lifted = false,
    dropBefore = false,
    dropAfter = false,
    onEdit,
    onOpenChat,
    onDelete,
  }: Props = $props();

  const projectName = $derived(projectLabelForPath(card.projectPath, projects));
  const cardProvider = $derived(providers.find((entry) => entry.id === card.provider));
  const cardModelInfo = $derived(card.model ? cardProvider?.models[card.model] : undefined);
  const cardModelLabel = $derived.by(() => {
    if (!card.model) return null;
    const { name, level } = modelLabel(cardProvider?.models ?? {}, card.model);
    return level ? `${name} · ${REASONING_LABELS[level]}` : name;
  });
</script>

<article
  class="kb-card"
  class:is-dragging={dragging}
  class:is-lifted={lifted}
  class:is-drop-before={dropBefore}
  class:is-drop-after={dropAfter}
  class:is-working={sessionStatus === "working"}
  data-card-id={lifted ? undefined : card.id}
  aria-label={card.title}
>
  <div class="kb-card-top">
    <button class="kb-card-title" type="button" aria-haspopup="dialog" onclick={() => onEdit?.()}>
      {card.title}
    </button>
    <button
      class="kb-icon-btn kb-card-hover-btn"
      type="button"
      aria-label={t("Edit task")}
      aria-haspopup="dialog"
      data-tooltip={t("Edit task")}
      onclick={() => onEdit?.()}
    >
      <Icon name="edit" size={13} />
    </button>
  </div>

  {#if card.description}
    <p class="kb-card-desc">{card.description}</p>
  {/if}

  {#if (showProject && projectName) || card.priority !== "normal" || cardModelLabel || sessionStatus || card.pullRequest}
    <div class="kb-card-tags">
      {#if card.priority === "high"}
        <span class="kb-tag kb-tag--high">{t("High")}</span>
      {:else if card.priority === "low"}
        <span class="kb-tag kb-tag--low">{t("Low")}</span>
      {/if}
      {#if showProject && projectName}
        <span class="kb-tag" data-tooltip={card.projectPath ?? projectName}>
          <Icon name="folder" size={11} />
          <span>{projectName}</span>
        </span>
      {/if}
      {#if card.model && cardModelLabel}
        <span class="kb-tag" data-tooltip={cardModelLabel}>
          <ModelGlyph modelId={card.model} model={cardModelInfo} provider={cardProvider} size={12} />
          <span>{cardModelLabel}</span>
        </span>
      {/if}
      {#if card.pullRequest}<PullRequestChip pullRequest={card.pullRequest} />{/if}
      {#if sessionStatus === "working"}
        <span class="kb-tag kb-tag--working">{t("running")}</span>
      {:else if sessionStatus === "done"}
        <span class="kb-tag kb-tag--done">{t("done")}</span>
      {:else if sessionStatus === "error"}
        <span class="kb-tag kb-tag--error">{t("error")}</span>
      {/if}
    </div>
  {/if}

  <div class="kb-card-foot">
    <button class="kb-chat-pill" type="button" onclick={() => onOpenChat?.()}>
      <Icon name={card.sessionId ? "arrow-up-right" : "spark"} size={12} />
      <span>{card.sessionId ? t("Open chat") : t("Start chat")}</span>
    </button>

    <button
      class="kb-icon-btn kb-card-hover-btn is-danger"
      type="button"
      aria-label={t("Delete")}
      aria-haspopup="dialog"
      data-tooltip={t("Delete")}
      onclick={() => onDelete?.()}
    >
      <Icon name="trash" size={13} />
    </button>
  </div>
</article>
