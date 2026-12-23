<script lang="ts">
  import { t } from "../../lib/i18n.svelte";
  import { projectLabelForPath, type KanbanCard } from "../../lib/kanban/types";
  import type { Project, TaskStatusKind } from "../../lib/types";
  import Icon from "../Icon.svelte";
  import PullRequestChip from "./PullRequestChip.svelte";

  interface Props {
    card: KanbanCard;
    projects: Project[];
    showProject: boolean;
    sessionStatus: TaskStatusKind | null;
    dragging?: boolean;
    lifted?: boolean;
    dropBefore?: boolean;
    dropAfter?: boolean;
    onEdit?: () => void;
    onOpenChat?: () => void;
  }

  let {
    card,
    projects,
    showProject,
    sessionStatus,
    dragging = false,
    lifted = false,
    dropBefore = false,
    dropAfter = false,
    onEdit,
    onOpenChat,
  }: Props = $props();

  const projectName = $derived(showProject ? projectLabelForPath(card.projectPath, projects) : null);
  const chat = $derived(card.sessionId ? t("Open chat") : t("Start chat"));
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
  <button class="kb-card-title" type="button" aria-haspopup="dialog" onclick={() => onEdit?.()}>
    {card.title}
  </button>

  {#if card.description}
    <p class="kb-card-desc">{card.description}</p>
  {/if}

  {#if card.priority !== "normal" || card.milestone || projectName || card.sessionId || card.pullRequest}
    <div class="kb-card-tags">
      {#if card.priority !== "normal"}
        <span class="kb-tag kb-tag--{card.priority}">
          <Icon name={card.priority === "high" ? "arrow-up" : "arrow-down"} size={12} stroke={2.2} />
          <span>{card.priority === "high" ? t("High") : t("Low")}</span>
        </span>
      {/if}
      {#if card.milestone}
        <span class="kb-tag kb-tag--milestone"><Icon name="star" size={12} /><span>{card.milestone}</span></span>
      {/if}
      {#if projectName}
        <span class="kb-tag" data-tooltip={card.projectPath ?? projectName}>
          <Icon name="folder" size={12} />
          <span>{projectName}</span>
        </span>
      {/if}
      {#if card.pullRequest}<PullRequestChip pullRequest={card.pullRequest} />{/if}
      {#if sessionStatus === "working"}
        <span class="kb-tag kb-tag--working">{t("running")}</span>
      {:else if sessionStatus === "done"}
        <span class="kb-tag kb-tag--done">{t("done")}</span>
      {:else if sessionStatus === "error"}
        <span class="kb-tag kb-tag--error">{t("error")}</span>
      {:else if card.sessionId}
        <span class="kb-tag"><Icon name="chat" size={12} /><span>{t("Chat")}</span></span>
      {/if}
    </div>
  {/if}

  {#if onOpenChat}
    <button class="kb-icon-btn kb-card-chat" type="button" aria-label={chat} data-tooltip={chat} onclick={() => onOpenChat()}>
      <Icon name={card.sessionId ? "arrow-up-right" : "spark"} size={14} />
    </button>
  {/if}
</article>
