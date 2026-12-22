<script lang="ts">
  import "./kanban.css";
  import "./kanban-cards.css";
  import "./kanban-controls.css";
  import { phone } from "../../lib/phone.svelte";
  import { tick } from "svelte";
  import { i18n, t } from "../../lib/i18n.svelte";
  import { navigateChoice } from "../../lib/kanban/selection";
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
  import Dialog from "../Dialog.svelte";
  import KanbanQuickAdd from "./KanbanQuickAdd.svelte";
  import KanbanBoardModal from "./KanbanBoardModal.svelte";
  import KanbanCardModal from "./KanbanCardModal.svelte";
  import KanbanCardView from "./KanbanCardView.svelte";

  interface Props {
    kanban: KanbanStore;
    run: RunStore;
    onClose: () => void;
    milestones: string[];
    onNew: () => void;
    onDelete: () => void;
  }

  let { kanban, run, onClose, milestones, onNew, onDelete }: Props = $props();

  let query = $state("");
  let boardModal = $state<{ open: boolean; board: KanbanBoard | null }>({ open: false, board: null });
  let cardModal = $state<{ open: boolean; columnId: string; card: KanbanCard | null }>({
    open: false,
    columnId: "",
    card: null,
  });
  const panelId = $props.id();
  let searchInput: HTMLInputElement;
  let tabs: HTMLDivElement;
  let pendingDelete = $state<{ kind: "card"; card: KanbanCard } | { kind: "board" } | null>(null);
  let dragSession = $state<{ cardId: string; width: number } | null>(null);
  let dragGhostStyle = $state("");
  let dropTarget = $state<CardDropTarget | null>(null);
  let columnIndex = $state(0);
  let boardScrollEl = $state<HTMLDivElement | null>(null);

  const board = $derived(kanban.activeBoard);
  const firstColumnId = $derived(board.columns[0]?.id ?? "backlog");
  const needle = $derived(query.trim().toLocaleLowerCase(i18n.locale));
  const showProjectOnCards = $derived(board.scope.kind !== "project");
  const dragCardId = $derived(dragSession?.cardId ?? null);
  const draggedCard = $derived(
    dragCardId ? (board.cards.find((entry) => entry.id === dragCardId) ?? null) : null,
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

  const filtered = $derived(!needle ? board.cards : board.cards.filter((card) =>
    card.title.toLocaleLowerCase(i18n.locale).includes(needle) ||
    card.description.toLocaleLowerCase(i18n.locale).includes(needle),
  ));
  const noResults = $derived(Boolean(needle && !filtered.length));

  function clearSearch(): void {
    query = "";
    searchInput.focus();
  }

  function activateBoard(id: string): void {
    if (id === board.id) return;
    query = "";
    kanban.selectBoard(id);
    if (phone.current) boardScrollEl?.scrollTo(0,0);
  }

  async function confirmDelete(): Promise<void> {
    if (!pendingDelete) return;
    const target = pendingDelete;
    pendingDelete = null;
    if (target.kind === "board") {
      onDelete();
      boardModal = { open: false, board: null };
      query = "";
    } else {
      kanban.deleteCard(board.id, target.card.id);
      cardModal = { open: false, columnId: "", card: null };
    }
    await tick();
    if (target.kind === "board") {
      tabs.querySelector<HTMLElement>('[aria-selected="true"]')?.focus();
    } else if (noResults) {
      searchInput.focus();
    } else {
      const column = [...(boardScrollEl?.querySelectorAll<HTMLElement>("[data-col-id]") ?? [])]
        .find((node) => node.dataset.colId === target.card.columnId);
      column?.querySelector<HTMLElement>(".kb-add-trigger, .kb-quick-input")?.focus();
    }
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
      <div class="kb-boards-rail">
        <div class="kb-boards" bind:this={tabs} role="tablist" aria-label={t("Kanban boards")}>
          {#each kanban.boards as entry (entry.id)}
            <button
              class="kb-board-tab"
              class:is-active={entry.id === board.id}
              role="tab"
              id={`${panelId}-${entry.id}`}
              aria-controls={panelId}
              data-tooltip={entry.name}
              tabindex={entry.id === board.id ? 0 : -1}
              onkeydown={navigateChoice}
              aria-selected={entry.id === board.id}
              type="button"
              onclick={() => activateBoard(entry.id)}
            >
              <span>{entry.name}</span>
              <span class="kb-board-count">{entry.cards.length}</span>
            </button>
          {/each}
        </div>
        <button
          class="kb-board-add"
          type="button"
          aria-haspopup="dialog"
          aria-label={t("New Kanban board")}
          data-tooltip={t("New Kanban board")}
          onclick={onNew}
        >
          <Icon name="plus" size={14} />
        </button>
      </div>

      <button
        class="kb-scope-pill"
        type="button"
        data-tooltip={scopeLabel(board)}
        aria-label={`${t("Board settings")}: ${scopeLabel(board)}`}
        aria-haspopup="dialog"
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
          bind:this={searchInput}
          bind:value={query}
          onkeydown={(event) => {
            if (event.key !== "Escape") return;
            event.stopPropagation();
            if (event.isComposing) return;
            event.preventDefault();
            clearSearch();
          }}
          type="text"
          placeholder={t("Filter tasks")}
          aria-label={t("Filter tasks")}
        />
        {#if query}
          <button
            class="kb-icon-btn"
            type="button"
            aria-label={t("Clear search")}
            onclick={clearSearch}
          >
            <Icon name="x" size={12} />
          </button>
        {/if}
      </div>

      <button
        class="kb-btn kb-btn--primary"
        aria-haspopup="dialog"
        type="button"
        onclick={() => (cardModal = { open: true, columnId: phone.current ? board.columns[columnIndex]?.id ?? firstColumnId : firstColumnId, card: null })}
      >
        <Icon name="plus" size={14} />
        <span>{t("New task")}</span>
      </button>

      <button
        class="kb-icon-btn"
        type="button"
        aria-haspopup="dialog"
        aria-label={t("Board settings")}
        data-tooltip={t("Board settings")}
        onclick={() => (boardModal = { open: true, board })}
      >
        <Icon name="settings" size={15} />
      </button>

      {#if !phone.current}<button
        class="kb-icon-btn"
        type="button"
        aria-label={t("Close")}
        data-tooltip={t("Back to chat")}
        onclick={onClose}
      >
        <Icon name="x" size={15} />
      </button>{/if}
    </div>
  </header>

  {#if phone.current}
    <div class="kb-pager">
      {#each board.columns as column, index (column.id)}
        <button aria-label={column.title} aria-current={columnIndex === index}
          onclick={() => boardScrollEl?.scrollTo({left:index * boardScrollEl.clientWidth})}><span></span></button>
      {/each}
    </div>
  {/if}
  <div onscroll={(event) => { if (phone.current) columnIndex = Math.round(event.currentTarget.scrollLeft / event.currentTarget.clientWidth); }} class="kb-board-scroll" id={panelId} role="tabpanel" aria-labelledby={`${panelId}-${board.id}`}
    bind:this={boardScrollEl} use:boardPan>
    {#if noResults}
      <div class="kb-no-results">
        <p role="status">{t("No results")}</p>
        <button type="button" class="st-btn st-btn--quiet" onclick={clearSearch}>{t("Clear search")}</button>
      </div>
    {/if}
    <div
      class="kb-columns"
      hidden={noResults}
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
        {@const cards = filtered.filter((card) => card.columnId === column.id)}
        {@const lastDropId = cards.filter((entry) => entry.id !== dragCardId).at(-1)?.id}
        <div
          class="kb-col"
          class:is-empty={cards.length === 0}
          class:is-drop-target={dropTarget?.columnId === column.id && !dropTarget.beforeCardId}
          data-col-id={column.id}
          role="region"
          aria-label={column.title}
        >
          <div class="kb-col-head">
            <div class="kb-col-title-wrap">
              <span class="kb-col-dot role-{column.role}" aria-hidden="true"></span>
              <h2 class="kb-col-title" data-tooltip={column.title}>{column.title}</h2>
              <span class="kb-col-count">{cards.length}</span>
            </div>
            <button
              class="kb-icon-btn"
              type="button"
              aria-label={`${t("New task")}: ${column.title}`}
              aria-haspopup="dialog"
              data-tooltip={t("New task")}
              onclick={() => (cardModal = { open: true, columnId: column.id, card: null })}
            >
              <Icon name="edit" size={14} />
            </button>
          </div>

          <div class="kb-col-list">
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
                onDelete={() => pendingDelete = { kind: "card", card }}
              />
            {/each}
          </div>

          {#key board.id}
            <KanbanQuickAdd onAdd={(title) => {
              kanban.createCard(board.id, { columnId: column.id, title });
              query = "";
            }} />
          {/key}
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
    canDelete
    onSave={(data) => {
      if (boardModal.board) kanban.updateBoard(boardModal.board.id, data);

      boardModal = { open: false, board: null };
    }}
    onDelete={boardModal.board ? () => pendingDelete = { kind: "board" } : undefined}
    onDismiss={() => (boardModal = { open: false, board: null })}
  />
{/if}

{#if cardModal.open}
  <KanbanCardModal
    {board} {milestones}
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
      else { kanban.createCard(board.id, data); query = ""; }
      cardModal = { open: false, columnId: "", card: null };
    }}
    onDelete={cardModal.card ? () => pendingDelete = { kind: "card", card: cardModal.card! } : undefined}
    onDismiss={() => (cardModal = { open: false, columnId: "", card: null })}
  />
{/if}

{#if pendingDelete}
  <Dialog
    title={pendingDelete.kind === "board" ? t("Delete “{0}”?", [board.name]) : t("Delete task?")}
    description={pendingDelete.kind === "board" ? `${t("Tasks")}: ${board.cards.length.toLocaleString(i18n.locale)}` : pendingDelete.card.title}
    onDismiss={() => pendingDelete = null}
  >
    {#snippet actions()}
      <button class="st-btn st-btn--quiet" type="button" onclick={() => pendingDelete = null}>{t("Cancel")}</button>
      <button class="st-btn st-btn--danger" type="button" onclick={confirmDelete}>
        {pendingDelete?.kind === "board" ? t("Delete board") : t("Delete")}
      </button>
    {/snippet}
  </Dialog>
{/if}
