<script lang="ts">
  import "./kanban.css";
  import "./kanban-cards.css";
  import "./kanban-controls.css";
  import { tick } from "svelte";
  import { i18n, t } from "../../lib/i18n.svelte";
  import { boardPan } from "../../lib/kanban/board-pan";
  import {
    animateCardLanding,
    type CardDragEnd,
    type CardDragStart,
    kanbanCardDrag,
  } from "../../lib/kanban/card-drag";
  import type { CardDropTarget } from "../../lib/kanban/card-physics";
  import {
    defaultProjectPathForBoard,
    projectLabelForPath,
    type KanbanBoard,
    type KanbanCard,
  } from "../../lib/kanban/types";
  import type { KanbanStore } from "../../lib/kanban/store.svelte";
  import type { RunStore } from "../../lib/run.svelte";
  import type { TaskStatusKind } from "../../lib/types";
  import Icon from "../Icon.svelte";
  import KanbanBoardModal from "./KanbanBoardModal.svelte";
  import KanbanCardModal from "./KanbanCardModal.svelte";
  import KanbanCardView from "./KanbanCardView.svelte";

  interface Props {
    kanban: KanbanStore;
    run: RunStore;
    onClose: () => void;
  }

  let { kanban, run, onClose }: Props = $props();

  let query = $state("");
  let boardModal = $state<{ open: boolean; board: KanbanBoard | null }>({ open: false, board: null });
  let cardModal = $state<{ open: boolean; columnId: string; card: KanbanCard | null }>({
    open: false,
    columnId: "",
    card: null,
  });
  let quickAddCol = $state<string | null>(null);
  let quickTitle = $state("");
  let dragSession = $state<{ cardId: string; width: number } | null>(null);
  let dragGhostStyle = $state("");
  let dropTarget = $state<CardDropTarget | null>(null);
  let boardScrollEl = $state<HTMLDivElement | null>(null);

  const board = $derived(kanban.activeBoard);
  const firstColumnId = $derived(board.columns[0]?.id ?? "backlog");
  const needle = $derived(query.trim().toLocaleLowerCase(i18n.locale));
  const showProjectOnCards = $derived(board.scope.kind !== "project");
  const dragCardId = $derived(dragSession?.cardId ?? null);
  const draggedCard = $derived(
    dragSession ? (board.cards.find((entry) => entry.id === dragSession.cardId) ?? null) : null,
  );

  function scopeLabel(target: KanbanBoard): string {
    if (target.scope.kind === "all") return t("All projects");
    if (target.scope.kind === "project") {
      return projectLabelForPath(target.scope.path, run.projects) ?? t("One project");
    }
    return t("{0} projects", [target.scope.paths.length]);
  }

  function statusForCard(card: KanbanCard): TaskStatusKind | null {
    if (!card.sessionId) return null;
    const session = run.sessions.find((s) => s.id === card.sessionId);
    if (session) return run.statusOf(session);
    for (const project of run.projects) {
      const task = project.tasks?.find((entry) => entry.id === card.sessionId);
      if (task) return task.status;
    }
    return null;
  }

  function cardsIn(columnId: string): KanbanCard[] {
    return board.cards.filter((card) => {
      if (card.columnId !== columnId) return false;
      if (!needle) return true;
      return (
        card.title.toLocaleLowerCase(i18n.locale).includes(needle) ||
        card.description.toLocaleLowerCase(i18n.locale).includes(needle)
      );
    });
  }

  function submitQuickAdd(columnId: string): void {
    const clean = quickTitle.trim();
    if (!clean) {
      quickAddCol = null;
      return;
    }
    kanban.createCard(board.id, { columnId, title: clean });
    quickTitle = "";
    quickAddCol = null;
  }

  function startCardDrag(session: CardDragStart): void {
    dragSession = { cardId: session.cardId, width: session.width };
    dragGhostStyle = session.style;
  }

  async function finishCardDrag(result: CardDragEnd): Promise<void> {
    const { cardId, target, physics, cancelled } = result;
    if (!cancelled && target) {
      kanban.moveCard(board.id, cardId, target.columnId, target.beforeCardId);
    }
    dragSession = null;
    dragGhostStyle = "";
    dropTarget = null;
    await tick();
    animateCardLanding(boardScrollEl, cardId, physics);
  }
</script>

<section class="kb-shell" aria-label={t("Kanban")}>
  <header class="kb-head">
    <div class="kb-head-left">
      <div class="kb-boards" role="tablist" aria-label={t("Kanban boards")}>
        {#each kanban.boards as entry (entry.id)}
          <button
            class="kb-board-tab"
            class:is-active={entry.id === board.id}
            role="tab"
            aria-selected={entry.id === board.id}
            type="button"
            onclick={() => kanban.selectBoard(entry.id)}
          >
            <span>{entry.name}</span>
            <span class="kb-board-count">{entry.cards.length}</span>
          </button>
        {/each}
        <button
          class="kb-board-add"
          type="button"
          aria-label={t("New Kanban board")}
          data-tooltip={t("New Kanban board")}
          onclick={() => (boardModal = { open: true, board: null })}
        >
          <Icon name="plus" size={14} />
        </button>
      </div>

      <button
        class="kb-scope-pill"
        type="button"
        data-tooltip={t("Board settings")}
        onclick={() => (boardModal = { open: true, board })}
      >
        <Icon name="folder" size={13} />
        <span>{scopeLabel(board)}</span>
      </button>
    </div>

    <div class="kb-head-right">
      <div class="kb-search">
        <Icon name="search" size={13} />
        <input
          bind:value={query}
          type="text"
          placeholder={t("Filter tasks")}
          aria-label={t("Filter tasks")}
        />
        {#if query}
          <button
            class="kb-icon-btn"
            type="button"
            aria-label={t("Clear search")}
            onclick={() => (query = "")}
          >
            <Icon name="x" size={12} />
          </button>
        {/if}
      </div>

      <button
        class="kb-btn kb-btn--primary"
        type="button"
        onclick={() => (cardModal = { open: true, columnId: firstColumnId, card: null })}
      >
        <Icon name="plus" size={14} />
        <span>{t("New task")}</span>
      </button>

      <button
        class="kb-icon-btn"
        type="button"
        aria-label={t("Board settings")}
        data-tooltip={t("Board settings")}
        onclick={() => (boardModal = { open: true, board })}
      >
        <Icon name="settings" size={15} />
      </button>

      <button
        class="kb-icon-btn"
        type="button"
        aria-label={t("Close")}
        data-tooltip={t("Back to chat")}
        onclick={onClose}
      >
        <Icon name="x" size={15} />
      </button>
    </div>
  </header>

  <div class="kb-board-scroll" bind:this={boardScrollEl} use:boardPan>
    <div
      class="kb-columns"
      use:kanbanCardDrag={{
        getScrollContainer: () => boardScrollEl,
        onStart: startCardDrag,
        onStyleChange: (style) => {
          dragGhostStyle = style;
        },
        onTargetChange: (target) => {
          dropTarget = target;
        },
        onEnd: (result) => {
          void finishCardDrag(result);
        },
      }}
    >
      {#each board.columns as column (column.id)}
        {@const cards = cardsIn(column.id)}
        {@const lastDropId = cards.filter((entry) => entry.id !== dragCardId).at(-1)?.id}
        <div
          class="kb-col"
          class:is-drop-target={dropTarget?.columnId === column.id && !dropTarget.beforeCardId}
          data-col-id={column.id}
          role="region"
          aria-label={column.title}
        >
          <div class="kb-col-head">
            <div class="kb-col-title-wrap">
              <span class="kb-col-dot role-{column.role}" aria-hidden="true"></span>
              <h2 class="kb-col-title">{column.title}</h2>
              <span class="kb-col-count">{cards.length}</span>
            </div>
            <button
              class="kb-icon-btn"
              type="button"
              aria-label={t("Add task")}
              data-tooltip={t("Add task")}
              onclick={() => (cardModal = { open: true, columnId: column.id, card: null })}
            >
              <Icon name="plus" size={14} />
            </button>
          </div>

          <div class="kb-col-list">
            {#if cards.length === 0}
              <p class="kb-col-empty">{t("Drop a task here or add one below")}</p>
            {:else}
              {#each cards as card (card.id)}
                <KanbanCardView
                  {card}
                  projects={run.projects}
                  providers={run.info?.providers ?? []}
                  showProject={showProjectOnCards}
                  sessionStatus={statusForCard(card)}
                  dragging={dragCardId === card.id}
                  dropBefore={
                    dropTarget?.columnId === column.id && dropTarget.beforeCardId === card.id
                  }
                  dropAfter={
                    dropTarget?.columnId === column.id &&
                    !dropTarget.beforeCardId &&
                    lastDropId === card.id
                  }
                  onEdit={() => (cardModal = { open: true, columnId: column.id, card })}
                  onOpenChat={() => void kanban.openInChat(board.id, card.id)}
                  onDelete={() => kanban.deleteCard(board.id, card.id)}
                />
              {/each}
            {/if}
          </div>

          <div class="kb-add-box">
            {#if quickAddCol === column.id}
              <form
                class="kb-quick-form"
                onsubmit={(e) => {
                  e.preventDefault();
                  submitQuickAdd(column.id);
                }}
              >
                <input
                  class="kb-quick-input"
                  bind:value={quickTitle}
                  placeholder={t("Task title...")}
                  maxlength={160}
                  onkeydown={(e) => {
                    if (e.key === "Escape") {
                      e.stopPropagation();
                      quickAddCol = null;
                      quickTitle = "";
                    }
                  }}
                />
                <div class="kb-quick-actions">
                  <button class="kb-btn kb-btn--primary" type="submit" disabled={!quickTitle.trim()}>
                    {t("Add")}
                  </button>
                  <button
                    class="kb-icon-btn"
                    type="button"
                    aria-label={t("Cancel")}
                    onclick={() => {
                      quickAddCol = null;
                      quickTitle = "";
                    }}
                  >
                    <Icon name="x" size={13} />
                  </button>
                </div>
              </form>
            {:else}
              <button
                class="kb-add-trigger"
                type="button"
                onclick={() => {
                  quickAddCol = column.id;
                  quickTitle = "";
                }}
              >
                <Icon name="plus" size={14} />
                <span>{t("Add task")}</span>
              </button>
            {/if}
          </div>
        </div>
      {/each}
    </div>
  </div>

  {#if dragSession && draggedCard}
    <div
      class="kb-drag-ghost"
      aria-hidden="true"
      inert
      style={`${dragGhostStyle} width: ${dragSession.width}px;`}
    >
      <KanbanCardView
        card={draggedCard}
        projects={run.projects}
        providers={run.info?.providers ?? []}
        showProject={showProjectOnCards}
        sessionStatus={statusForCard(draggedCard)}
        lifted={true}
      />
    </div>
  {/if}
</section>

{#if boardModal.open}
  <KanbanBoardModal
    board={boardModal.board}
    projects={run.projects}
    canDelete={kanban.boards.length > 1}
    onSave={(data) => {
      if (boardModal.board) kanban.updateBoard(boardModal.board.id, data);
      else kanban.createBoard(data);
      boardModal = { open: false, board: null };
    }}
    onDelete={boardModal.board
      ? () => {
          kanban.deleteBoard(boardModal.board!.id);
          boardModal = { open: false, board: null };
        }
      : undefined}
    onDismiss={() => (boardModal = { open: false, board: null })}
  />
{/if}

{#if cardModal.open}
  <KanbanCardModal
    {board}
    card={cardModal.card}
    defaultColumnId={cardModal.columnId || firstColumnId}
    defaultProjectPath={defaultProjectPathForBoard(board, run.info?.cwd ?? null, run.projects)}
    projects={run.projects}
    providers={run.info?.providers ?? []}
    defaultProvider={run.provider}
    defaultModel={run.info?.model ?? ""}
    defaultReasoning={run.reasoning}
    defaultVariant={run.variant}
    files={run.files}
    contexts={run.contextMentions}
    onRequestFiles={() => void run.loadFiles()}
    onSave={(data) => {
      if (cardModal.card) kanban.updateCard(board.id, cardModal.card.id, data);
      else kanban.createCard(board.id, data);
      cardModal = { open: false, columnId: "", card: null };
    }}
    onDelete={cardModal.card
      ? () => {
          kanban.deleteCard(board.id, cardModal.card!.id);
          cardModal = { open: false, columnId: "", card: null };
        }
      : undefined}
    onDismiss={() => (cardModal = { open: false, columnId: "", card: null })}
  />
{/if}
