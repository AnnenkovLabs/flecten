<script lang="ts">
  import { fly } from "svelte/transition";
  import { prefersReducedMotion } from "../lib/motion";
  import { taskCard } from "../lib/task-card.svelte";
  import Icon from "./Icon.svelte";

  const id = $props.id();
  let card: HTMLDivElement;
  let height = 0;
  let resizing: Animation | undefined;

  $effect.pre(() => {
    taskCard.row;
    height = taskCard.open && card?.matches(":popover-open") ? card.offsetHeight : 0;
  });

  $effect(() => {
    const { row, open } = taskCard;
    if (!open || !row) {
      if (card.matches(":popover-open")) card.hidePopover();
      return;
    }
    const bounds = row.getBoundingClientRect();
    // Written before opening, so a fresh card appears in place instead of travelling there.
    card.style.setProperty("--x", `${(row.closest(".sidebar") ?? row).getBoundingClientRect().right}px`);
    card.style.setProperty("--y", `${bounds.top + bounds.height / 2}px`);
    if (!card.matches(":popover-open")) card.showPopover();
    resizing?.cancel();
    const next = card.offsetHeight;
    if (height && height !== next && !prefersReducedMotion()) {
      resizing = card.animate({ height: [`${height}px`, `${next}px`] }, { duration: 320, easing: "cubic-bezier(0.32, 0.72, 0, 1)" });
    }
    const button = row.querySelector(".task-row");
    button?.setAttribute("aria-describedby", id);
    return () => button?.removeAttribute("aria-describedby");
  });

  function swap(node: HTMLElement, { leaving }: { leaving: boolean }) {
    const travel = prefersReducedMotion() ? 0 : taskCard.travel;
    if (!travel) return { duration: 0 };
    return fly(node, { y: (leaving ? -6 : 6) * travel, duration: leaving ? 90 : 220, delay: leaving ? 0 : 40 });
  }

  function keydown(event: KeyboardEvent): void {
    if (event.key !== "Escape" || !taskCard.open) return;
    taskCard.hide();
    if (event.target instanceof Node && taskCard.row?.contains(event.target)) {
      event.preventDefault();
      event.stopPropagation();
    }
  }

  function outside(event: Event): void {
    if (!(event.target instanceof Node) || !card.contains(event.target)) taskCard.hide();
  }

  /** Only a scroll that moves the row matters: a conversation being written scrolls all the time. */
  function scrolled(event: Event): void {
    if (event.target instanceof Node && event.target.contains(taskCard.row ?? null)) taskCard.hide();
  }
</script>

<svelte:window onblur={taskCard.hide} onresize={taskCard.hide} />
<svelte:document onkeydowncapture={keydown} onpointerdowncapture={outside} onscrollcapture={scrolled} oninputcapture={taskCard.hide} />

<div {id} class="task-card" role="tooltip" popover="manual" bind:this={card}
  onpointerenter={taskCard.keep} onpointerleave={taskCard.leave}>
  {#key taskCard.row}
    {@const info = taskCard.info?.()}
    {#if info}
      <div class="content" in:swap|global={{ leaving: false }} out:swap|global={{ leaving: true }}>
        <p class="title">{info.title}</p>
        {#if info.meta}<p class="meta">{info.meta}</p>{/if}
        {#if info.time}<p class="meta">{info.time}</p>{/if}
        {#each info.facts as fact}
          <p class="fact">
            {#if fact.icon}<span class="fact-icon" style:color={fact.color}><Icon name={fact.icon} size={14} /></span>{/if}
            <span>{fact.text}</span>
          </p>
        {/each}
      </div>
    {/if}
  {/key}
</div>

<style>
  .task-card {
    position: fixed;
    inset: 0 auto auto 0;
    width: 272px;
    margin: 0;
    overflow: clip;
    border: 1px solid var(--line-strong);
    border-radius: calc(12px * var(--round));
    background: var(--raised);
    color: var(--text);
    box-shadow: 0 8px 24px rgba(0, 0, 0, 0.35);
    line-height: 1.4;
    overflow-wrap: anywhere;
    user-select: text;
    /* Level with the row, but never past the window's edge. */
    transform: translate(calc(var(--x) + 6px), clamp(8px, var(--y) - 50%, 100vh - 100% - 8px));
  }

  .task-card::backdrop { display: none; }

  @media (prefers-reduced-motion: no-preference) {
    .task-card {
      transition:
        transform 320ms var(--ease-drawer),
        opacity var(--overlay-time) var(--overlay-ease),
        translate var(--overlay-time) var(--overlay-ease),
        display var(--overlay-time) allow-discrete,
        overlay var(--overlay-time) allow-discrete;
    }

    .task-card:popover-open { --overlay-enter-ms: 180; }
    .task-card:not(:popover-open) { translate: -4px 0; }

    @starting-style {
      .task-card:popover-open { opacity: 0; translate: -4px 0; }
    }
  }

  .content {
    display: grid;
    gap: 4px;
    padding: 12px 14px;
  }

  /* The outgoing text leaves the flow, so the card already has the size of the new one. */
  .content:global([inert]) {
    position: absolute;
    inset: 0 0 auto;
  }

  .title {
    display: -webkit-box;
    overflow: hidden;
    font-size: 14px;
    font-weight: 600;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 6;
  }

  .meta, .fact { font-size: 12.5px; }
  .meta { color: var(--muted); }
  .fact {
    display: flex;
    gap: 6px;
    color: var(--text-2);
    white-space: pre-line;
  }
  .fact-icon { display: flex; flex: none; margin-block-start: 1.5px; }

  @media (forced-colors: active) {
    .task-card { border-color: CanvasText; background: Canvas; color: CanvasText; }
  }
</style>
