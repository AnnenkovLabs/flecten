<script lang="ts">
  import "./kanban.css";
  import "./kanban-cards.css";
  import "./kanban-controls.css";
  import { phone } from "../../lib/phone.svelte";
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
    type KanbanBoard,
    type KanbanCard,
  } from "../../lib/kanban/types";
  import type { KanbanStore } from "../../lib/kanban/store.svelte";
  import type { RunStore } from "../../lib/run.svelte";
  import type { TaskStatusKind } from "../../lib/types";
  import Icon from "../Icon.svelte";
  import Dialog from "../Dialog.svelte";
  import KanbanHeader from "./KanbanHeader.svelte";
  import { columnColor } from "../../lib/atlas/labels";
  import KanbanQuickAdd from "./KanbanQuickAdd.svelte";
  import KanbanBoardModal from "./KanbanBoardModal.svelte";
  import KanbanCardModal from "./KanbanCardModal.svelte";
  import KanbanCardView from "./KanbanCardView.svelte";

  /** `kanban` holds the one board to show. */
  interface Props {
    kanban: KanbanStore;
    run: RunStore;
    milestones: string[];
    icon: string;
    selectTitle: boolean;
    onIcon: (icon: string) => void;
    onDelete: () => void;
  }

  let { kanban, run, milestones, icon, selectTitle, onIcon, onDelete }: Props = $props();

  let query = $state("");
  let boardModal = $state<{ open: boolean; board: KanbanBoard | null }>({ open: false, board: null });
  let cardModal = $state<{ open: boolean; columnId: string; card: KanbanCard | null; title?: string }>({
    open: false,
    columnId: "",
    card: null,
  });
  let header = $state<KanbanHeader>();
  let adders = $state<Record<string, KanbanQuickAdd | undefined>>({});
  let pendingDelete = $state<KanbanCard | null>(null);
  let dragSession = $state<{ cardId: string; width: number } | null>(null);
  let dragGhostStyle = $state("");
  let dropTarget = $state<CardDropTarget | null>(null);
  let columnIndex = $state(0);
  let boardScrollEl = $state<HTMLDivElement | null>(null);

  const board = $derived(kanban.activeBoard);
  const localProjects = $derived(run.projects.filter((project) => !project.location));
  const firstColumnId = $derived(board.columns[0]?.id ?? "backlog");
  const needle = $derived(query.trim().toLocaleLowerCase(i18n.locale));
  const showProjectOnCards = $derived(board.scope.kind !== "project");
  const dragCardId = $derived(dragSession?.cardId ?? null);
  const draggedCard = $derived(
    dragCardId ? (board.cards.find((entry) => entry.id === dragCardId) ?? null) : null,
  );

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

  /** The new card lands at the end of the column, so the list follows it. */
  async function quickAdd(columnId: string, title: string): Promise<void> {
    kanban.createCard(board.id, { columnId, title });
    query = "";
    await tick();
    const list = boardScrollEl?.querySelector(`[data-col-id="${CSS.escape(columnId)}"] .kb-col-list`);
    list?.scrollTo({ top: list.scrollHeight });
  }

  async function confirmDelete(): Promise<void> {
    const target = pendingDelete;
    if (!target) return;
    pendingDelete = null;
    kanban.deleteCard(board.id, target.id);
    cardModal = { open: false, columnId: "", card: null };
    await tick();
    if (noResults) {
      void header?.openSearch();
      return;
    }
    const column = [...(boardScrollEl?.querySelectorAll<HTMLElement>("[data-col-id]") ?? [])]
      .find((node) => node.dataset.colId === target.columnId);
    column?.querySelector<HTMLElement>(".kb-add-trigger, .kb-quick-input")?.focus();
  }

  function rename(name: string): void {
    if (name) kanban.updateBoard(board.id, { name });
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
  <KanbanHeader bind:this={header} bind:query {icon} title={board.name} autofocus={selectTitle} {onIcon} onTitle={rename}
    onSettings={() => (boardModal = { open: true, board })} />

  {#if phone.current}
    <div class="kb-pager">
      {#each board.columns as column, index (column.id)}
        <button aria-label={column.title} aria-current={columnIndex === index}
          onclick={() => boardScrollEl?.scrollTo({left:index * boardScrollEl.clientWidth})}><span></span></button>
      {/each}
    </div>
  {/if}
  <div onscroll={(event) => { if (phone.current) columnIndex = Math.round(event.currentTarget.scrollLeft / event.currentTarget.clientWidth); }} class="kb-board-scroll" role="group" aria-label={board.name}
    bind:this={boardScrollEl} use:boardPan>
    {#if noResults}
      <div class="kb-no-results">
        <p role="status">{t("No results")}</p>
        <button type="button" class="st-btn st-btn--quiet" onclick={() => { query = ""; void header?.openSearch(); }}>{t("Clear search")}</button>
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
      {#each board.columns as column, index (column.id)}
        {@const cards = filtered.filter((card) => card.columnId === column.id)}
        {@const lastDropId = cards.filter((entry) => entry.id !== dragCardId).at(-1)?.id}
        <!-- The column is as tall as the board, so a card can be dropped below a short lane. -->
        <div
          class="kb-col"
          class:is-drop-target={dropTarget?.columnId === column.id && !dropTarget.beforeCardId}
          style:--col={columnColor(column.role, index)}
          data-col-id={column.id}
          role="region"
          aria-label={column.title}
        >
          <div class="kb-lane">
            <div class="kb-col-head">
              <h2 class="kb-col-title" data-tooltip={column.title}>{column.title}</h2>
              <span class="kb-col-count">{cards.length}</span>
              <button class="kb-icon-btn kb-col-add" type="button" aria-label={t("Add task to {0}", [column.title])}
                onclick={() => void adders[column.id]?.open()}>
                <Icon name="plus" size={15} />
              </button>
            </div>

            <div class="kb-col-list">
              {#each cards as card (card.id)}
                <KanbanCardView
                  {card}
                  projects={localProjects}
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
                />
              {/each}
            </div>

            {#key board.id}
              <KanbanQuickAdd
                bind:this={adders[column.id]}
                onAdd={(title) => void quickAdd(column.id, title)}
                onFull={(title) => (cardModal = { open: true, columnId: column.id, card: null, title })}
              />
            {/key}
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
        projects={localProjects}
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
    projects={localProjects}
    onSave={(data) => {
      if (boardModal.board) kanban.updateBoard(boardModal.board.id, data);

      boardModal = { open: false, board: null };
    }}
    onDelete={boardModal.board ? () => {
      boardModal = { open: false, board: null };
      onDelete();
    } : undefined}
    onDismiss={() => (boardModal = { open: false, board: null })}
  />
{/if}

{#if cardModal.open}
  <KanbanCardModal
    {board} {milestones}
    card={cardModal.card}
    defaultTitle={cardModal.title ?? ""}
    defaultColumnId={cardModal.columnId || firstColumnId}
    defaultProjectPath={defaultProjectPathForBoard(board, run.info?.location ? null : (run.info?.cwd ?? null), localProjects)}
    projects={localProjects}
    providers={run.info?.providers ?? []}
    defaultProvider={run.provider}
    defaultModel={run.info?.model ?? ""}
    defaultReasoning={run.reasoning}
    defaultVariant={run.variant}
    files={run.files}
    contexts={run.contextMentions}
    onRequestFiles={() => void run.loadFiles()}
    onSave={(data, changed) => {
      if (cardModal.card) kanban.updateCard(board.id, cardModal.card.id, changed);
      else { kanban.createCard(board.id, data); query = ""; }
      cardModal = { open: false, columnId: "", card: null };
    }}
    onDelete={cardModal.card ? () => (pendingDelete = cardModal.card) : undefined}
    onDismiss={() => (cardModal = { open: false, columnId: "", card: null })}
  />
{/if}

{#if pendingDelete}
  <Dialog title={t("Delete task?")} description={pendingDelete.title} onDismiss={() => (pendingDelete = null)}>
    {#snippet actions()}
      <button class="st-btn st-btn--quiet" type="button" onclick={() => (pendingDelete = null)}>{t("Cancel")}</button>
      <button class="st-btn st-btn--danger" type="button" onclick={confirmDelete}>{t("Delete")}</button>
    {/snippet}
  </Dialog>
{/if}
