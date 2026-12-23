<script lang="ts">
  import { PlanDataSchema } from "../../../shared/plan";
  import { chatLinks } from "../lib/chats";
  import { t } from "../lib/i18n.svelte";
  import { blockOf, planBlocks, sections, shownPlan } from "../lib/plan-blocks";
  import { type DraftComment, planReview } from "../lib/plan-review.svelte";
  import { type PlanSelection, planSelection } from "../lib/plan-selection";
  import { toolArgs } from "../lib/tool-presentation";
  import type { RunAction } from "../lib/types";
  import Icon from "./Icon.svelte";
  import Markdown from "./Markdown.svelte";
  import PlanNote from "./plan/PlanNote.svelte";

  let { action }: { action: RunAction } = $props();
  const chats = chatLinks();

  // Old calls carried the plan in their arguments.
  const input = $derived(toolArgs(action.detail?.input));
  const result = $derived(PlanDataSchema.safeParse(action.detail?.resultData).data);
  const item = $derived(planReview.waiting.find((each) => each.question.callId === action.id));
  const shown = $derived(item?.question.questions[0]?.plan);
  const waiting = $derived(Boolean(item) && !result);
  const draft = $derived(waiting ? planReview.draft(action.id) : undefined);
  const plan = $derived(shownPlan(input, result, shown));
  const text = $derived(draft?.text ?? plan.text);
  const blocks = $derived(planBlocks(text));
  const outline = $derived(sections(blocks));
  const changed = $derived(draft?.text === undefined ? (result?.changed ?? shown?.changed ?? []) : []);
  const notes = $derived(
    Object.groupBy(draft?.comments ?? result?.comments ?? [], (note) => blockOf(blocks, note)),
  );
  const status = $derived(
    result?.status === "approved"
      ? t("Approved")
      : result?.status === "changes"
        ? t("Changes requested")
        : result?.status === "dismissed"
          ? t("Not approved")
          : result?.status === "moved"
            ? t("Moved to a new chat")
            : waiting
              ? t("Waiting for your decision")
              : "",
  );

  let showChanges = $state(false);
  let editing = $state<string>();
  let selected = $state.raw<PlanSelection>();
  let composing = $state.raw<{ block: number; quote: string }>();
  let body = $state<HTMLElement>();

  $effect(() => {
    if (result) planReview.forget(action.id);
  });

  const update = (comments: DraftComment[]) =>
    planReview.save(action.id, { ...planReview.draft(action.id), comments });

  function add(comment: string): void {
    const block = composing && blocks[composing.block];
    if (!composing || !block) return;
    const note = {
      id: crypto.randomUUID(),
      block: block.raw,
      section: block.section,
      quote: composing.quote,
      comment,
    };
    // Kept in the order of the passages they are about.
    update(
      [...planReview.draft(action.id).comments, note].sort(
        (a, b) => blockOf(blocks, a) - blockOf(blocks, b),
      ),
    );
    composing = undefined;
  }

  function saveEdit(): void {
    const next = editing?.trim();
    const { text: _, ...rest } = planReview.draft(action.id);
    planReview.save(action.id, next && next !== plan.text.trim() ? { ...rest, text: next } : rest);
    editing = undefined;
  }

  const jump = (block: number) =>
    body?.querySelector(`[data-block="${block}"]`)?.scrollIntoView({ block: "start", behavior: "smooth" });
</script>

{#if text}
  <article class="plan" aria-label={t("Plan")}>
    <header class="plan-head">
      <Icon name="tasks" size={14} />
      <h3>{plan.title}</h3>
      {#if status}<span class="plan-status" class:is-approved={result?.status === "approved"}>{status}</span>{/if}
      {#if draft?.text !== undefined}<span class="plan-status">{t("Edited")}</span>{/if}
      {#if changed.length > 0 && editing === undefined}
        <button class="st-btn st-btn--quiet" type="button" aria-pressed={showChanges}
          onclick={() => (showChanges = !showChanges)}>{t("Show changes")}</button>
      {/if}
      {#if waiting && editing === undefined}
        <button class="st-btn st-btn--quiet" type="button" onclick={() => ((editing = text), (composing = undefined))}>
          {t("Edit")}
        </button>
      {/if}
      {#if result?.status === "moved" && result.chatId && chats}
        <button class="st-btn" type="button" onclick={() => chats.open(result.chatId ?? "")}>{t("Open chat")}</button>
      {/if}
    </header>

    {#if waiting && editing !== undefined}
      <textarea class="plan-source" aria-label={t("Plan source")} spellcheck="false" bind:value={editing}></textarea>
      <div class="plan-actions">
        <button class="st-btn st-btn--quiet" type="button" onclick={() => (editing = undefined)}>{t("Cancel")}</button>
        <button class="st-btn" type="button" disabled={!editing.trim()} onclick={saveEdit}>{t("Save")}</button>
      </div>
    {:else}
      {#if outline.length >= 4}
        <nav class="plan-outline" aria-label={t("Outline")}>
          {#each outline as section (section.block)}
            <button type="button" onclick={() => jump(section.block)}>{section.name}</button>
          {/each}
        </nav>
      {/if}
      <div class="plan-body" bind:this={body} use:planSelection={(found) => (selected = waiting ? found : undefined)}>
        {#each blocks as block, index (index)}
          <div
            class="plan-block"
            class:is-heading={block.depth !== undefined}
            class:is-changed={showChanges && changed.some((line) => line >= block.from && line <= block.to)}
            data-block={index}
          >
            <Markdown text={block.raw} />
            {#if waiting && block.depth !== undefined}
              <button class="st-icon-btn plan-comment" type="button"
                aria-label={t("Comment on “{0}”", [block.section])} data-tooltip={t("Comment on this section")}
                onclick={() => (composing = { block: index, quote: "" })}>
                <Icon name="chat" size={13} />
              </button>
            {/if}
          </div>
          {#each notes[index] ?? [] as note ("id" in note ? note.id : note)}
            <PlanNote
              quote={note.quote}
              comment={note.comment}
              onSave={waiting && "id" in note
                ? (comment) => update(planReview.draft(action.id).comments.map((each) => (each.id === note.id ? { ...each, comment } : each)))
                : undefined}
              onRemove={"id" in note
                ? () => update(planReview.draft(action.id).comments.filter((each) => each.id !== note.id))
                : undefined}
            />
          {/each}
          {#if waiting && composing?.block === index}
            <PlanNote quote={composing.quote} onSave={add} onCancel={() => (composing = undefined)} />
          {/if}
        {/each}
        <!-- The message that answered the plan has no other place in the thread. -->
        {#if result?.feedback}<PlanNote quote="" comment={result.feedback} />{/if}
        {#if selected}
          <button class="st-btn plan-select" type="button" style:top="{selected.top}px" style:left="{selected.left}px"
            onpointerdown={(event) => event.preventDefault()}
            onclick={() => {
              if (!selected) return;
              composing = { block: selected.block, quote: selected.quote };
              selected = undefined;
              document.getSelection()?.removeAllRanges();
            }}>
            <Icon name="chat" size={13} />{t("Comment")}
          </button>
        {/if}
      </div>
    {/if}
  </article>
{/if}

<style>
  .plan {
    margin-block: 8px;
    padding: 12px 14px 14px;
    border-radius: calc(12px * var(--round));
    background: var(--surface);
    box-shadow: 0 0 0 1px var(--line-strong);
  }
  .plan-head {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px;
    padding-bottom: 8px;
    border-bottom: 1px solid var(--line);
    color: var(--muted);
  }
  h3 {
    flex: 1 1 200px;
    min-width: 0;
    margin: 0;
    color: var(--text);
    font-size: 14px;
    font-weight: 600;
    overflow-wrap: anywhere;
    text-wrap: balance;
  }
  .plan-status {
    font-size: 12px;
  }
  .plan-status.is-approved {
    color: var(--success);
  }
  .plan-head [aria-pressed="true"] {
    background: var(--raised-hover);
    color: var(--text);
  }
  .plan-outline {
    display: flex;
    flex-wrap: wrap;
    gap: 2px 14px;
    padding-block: 8px;
    border-bottom: 1px solid var(--line);
  }
  .plan-outline button {
    min-height: 24px;
    padding: 0;
    color: var(--muted);
    font-size: 12.5px;
    text-align: start;
  }
  .plan-outline button:hover {
    color: var(--text);
  }
  .plan-body {
    position: relative;
    padding-top: 10px;
  }
  .plan-block {
    position: relative;
    scroll-margin-top: 12px;
  }
  /* Every passage is its own Markdown, so the card spaces them. */
  .plan-block + .plan-block {
    margin-top: var(--space-2);
  }
  .plan-block.is-heading:not(:first-child) {
    margin-top: var(--space-5);
  }
  .plan-block.is-heading {
    padding-inline-end: 32px;
  }
  .plan-block.is-heading :global(.markdown :is(h1, h2, h3, h4, h5, h6)) {
    margin: 0;
  }
  .plan-block.is-changed::before {
    content: "";
    position: absolute;
    inset-block: 0;
    inset-inline-start: -9px;
    width: 2px;
    border-radius: 2px;
    background: var(--primary);
  }
  .plan-comment {
    position: absolute;
    top: 50%;
    right: 0;
    translate: 0 -50%;
    opacity: 0;
  }
  .plan-block:hover .plan-comment,
  .plan-comment:focus-visible {
    opacity: 1;
  }
  @media (hover: none) {
    .plan-comment {
      opacity: 1;
    }
  }
  .plan-select {
    position: absolute;
    z-index: 2;
    display: inline-flex;
    gap: 6px;
    background: var(--raised);
    box-shadow: 0 0 0 1px var(--line-strong);
  }
  .plan-source {
    display: block;
    width: 100%;
    min-height: 200px;
    max-height: 60dvh;
    margin-top: 10px;
    padding: 8px 10px;
    border: 0;
    border-radius: calc(8px * var(--round));
    background: var(--raised);
    box-shadow: 0 0 0 1px var(--line-strong);
    color: var(--text);
    font: 12.5px/1.6 var(--mono);
    field-sizing: content;
    resize: vertical;
  }
  .plan-source:focus-visible {
    outline: 2px solid var(--primary);
    outline-offset: 0;
  }
  .plan-actions {
    display: flex;
    justify-content: flex-end;
    gap: 6px;
    margin-top: 8px;
  }
</style>
