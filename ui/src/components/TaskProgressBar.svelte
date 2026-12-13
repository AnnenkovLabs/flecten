<script lang="ts">
  import { fly } from "svelte/transition";
  import { isTaskProgressSettled, type TaskProgress } from "../../../shared/task-progress";
  import { t } from "../lib/i18n.svelte";
  import { reducedMotion } from "../lib/media.svelte";
  import { progressCount, progressLabel } from "../lib/run/progress-labels";
  import type { ProgressView } from "../lib/run/progress.svelte";
  import Icon from "./Icon.svelte";
  import ProgressDetails from "./ProgressDetails.svelte";

  let { snapshot, view, expanded, toggle }: {
    snapshot: TaskProgress;
    view: ProgressView;
    expanded: boolean;
    toggle: (() => void) | undefined;
  } = $props();

  const uid = $props.id();
  const label = $derived(progressLabel(snapshot));
  const count = $derived(progressCount(snapshot.detail));
  const settled = $derived(isTaskProgressSettled(snapshot));
  const showCount = $derived(snapshot.detail?.unit !== "rounds" && !settled);
  const complete = $derived(snapshot.status === "complete");
  const attention = $derived(!settled && (snapshot.attention || snapshot.status === "waiting"));
  let root: HTMLDivElement;
  let open = $state(false);
  let pinned = $state(false);
  let now = $state(Date.now());
  let lastTime = 0;
  let drifting = $state(false);
  const projected = $derived(view.project(snapshot, Math.max(now, snapshot.at)));
  const percent = $derived(projected.percent);
  const digits = $derived(String(percent).padStart(3, " ").split(""));
  const duration = $derived(reducedMotion.current ? 0 : 220);

  // A real update gets one uninterrupted ease-out. Then the compositor joins
  // successive projections of the slow drift with straight, continuous segments.
  $effect(() => {
    const moving = snapshot.drift && !reducedMotion.current;
    if (snapshot.status !== "running" || (!snapshot.drift && !open)) return;
    let timer: number;
    function tick() {
      now = lastTime = Math.max(lastTime, Date.now());
      drifting = true;
      timer = window.setTimeout(tick, moving ? 200 : 1000);
    }
    drifting = false;
    now = lastTime = Math.max(lastTime, Date.now());
    timer = window.setTimeout(tick, moving ? 560 : 1000);
    return () => clearTimeout(timer);
  });

  $effect(() => {
    if (!settled || open) return;
    const last = snapshot;
    const timer = setTimeout(() => view.dismiss(last), 2400);
    return () => clearTimeout(timer);
  });

  function close() {
    pinned = open = false;
  }

  $effect(() => {
    if (!open) return;
    function outside(event: Event) {
      if (event.target instanceof Node && !root.contains(event.target)) close();
    }
    function escape(event: KeyboardEvent) {
      if (event.key === "Escape") {
        event.stopPropagation();
        close();
      }
    }
    document.addEventListener("pointerdown", outside, true);
    document.addEventListener("focusin", outside);
    document.addEventListener("keydown", escape, true);
    return () => {
      document.removeEventListener("pointerdown", outside, true);
      document.removeEventListener("focusin", outside);
      document.removeEventListener("keydown", escape, true);
    };
  });
</script>

{#snippet title()}
  <span class="title">
    {#if complete}<Icon name="check" size={15} stroke={2.4} />{/if}
    <span class="label">{label}</span>
    {#if count && showCount}<span class="count">{count.label} {count.count}</span>{/if}
  </span>
{/snippet}

<div
  class="meter"
  class:complete
  class:attention
  class:muted={settled && !complete}
  class:failed={snapshot.status === "failed"}
  bind:this={root}
  role="group"
  onpointerleave={() => { if (!pinned) open = false; }}
>
  <div class="summary">
    {#if toggle}
      <button class="todo-bar" type="button" aria-expanded={expanded}
        aria-label={t("Task checklist")} onclick={() => { close(); toggle?.(); }}>
        <span class="chevron" class:expanded><Icon name="chevron-right" size={14} /></span>
        {@render title()}
      </button>
    {/if}
    <button
      type="button"
      class="inspect"
      class:full={!toggle}
      aria-label={`${t("Task progress")} · ${label} · ${percent}%`}
      aria-expanded={open}
      aria-controls={open ? uid : undefined}
      aria-describedby={open ? uid : undefined}
      onpointerenter={(event) => { if (event.pointerType === "mouse") open = true; }}
      onfocus={(event) => { if (event.currentTarget.matches(":focus-visible")) open = true; }}
      onblur={close}
      onclick={() => { if (pinned) close(); else pinned = open = true; }}
    >
      {#if !toggle}{@render title()}{/if}
      <span class="value" aria-hidden="true">
        {#each digits as digit}
          <span class="place">
            {#key digit}
              <span in:fly={{ y: 8, duration }} out:fly={{ y: -8, duration }}>{digit}</span>
            {/key}
          </span>
        {/each}
        <span class="suffix">%</span>
      </span>
    </button>
  </div>
  <div class="track" role="progressbar" aria-label={t("Task progress")}
    aria-valuenow={percent} aria-valuetext={`${label} · ${percent}%`}>
    <span class:drifting={drifting && snapshot.drift}
      style:transform={`translateX(${(projected.value - 1) * 100}%)`}></span>
  </div>
  {#if open}
    <ProgressDetails id={uid} {snapshot} {projected} {now} {label} {count} />
  {/if}
</div>

<style>
  .meter {
    --tone: var(--primary);
    position: relative;
    font-size: 13px;
    font-variant-numeric: tabular-nums;
    color: var(--tone);
    transition: color 320ms var(--ease);
  }
  .attention { --tone: var(--warning); }
  .complete { --tone: var(--success); }
  .muted { --tone: var(--muted); }
  .failed { --tone: var(--error); }

  .summary, button, .title, .value {
    display: flex;
    align-items: center;
    min-width: 0;
  }
  button {
    min-height: 36px;
    border-radius: 6px;
    color: inherit;
    text-align: left;
    font-size: inherit;
  }
  .full, .todo-bar { flex: 1; }
  .inspect { justify-content: space-between; }
  .title { gap: 8px; }
  .chevron {
    display: flex;
    margin-right: 6px;
    color: var(--muted);
    transition: transform 200ms var(--ease);
  }
  .expanded { transform: rotate(90deg); }
  .label {
    overflow: hidden;
    color: var(--text-body);
    font-weight: 550;
    white-space: nowrap;
    text-overflow: ellipsis;
    transition: color 240ms var(--ease);
  }
  .attention .label, .complete .label, .failed .label { color: inherit; }
  .count {
    flex: none;
    color: var(--muted);
    font-size: 12px;
    white-space: nowrap;
  }
  .count::before { content: "·"; margin-right: 8px; }
  .value {
    flex: none;
    justify-content: end;
    overflow: hidden;
    min-width: 54px;
    height: 20px;
    transition: scale var(--t-touch) var(--ease);
    font-weight: 650;
  }
  .place { display: grid; min-width: 1ch; }
  .place span { grid-area: 1 / 1; text-align: center; }
  .suffix { margin-left: 1px; }
  .inspect:active .value { scale: .96; }
  .track {
    height: 4px;
    overflow: hidden;
    border-radius: 99px;
    background: var(--line-strong);
    pointer-events: none;
  }
  .track span {
    display: block;
    height: 100%;
    background: currentColor;
    border-radius: inherit;
    transition: transform 540ms cubic-bezier(.18, .82, .22, 1);
  }
  .track .drifting { transition: transform 200ms linear; }
  @media (prefers-reduced-motion: reduce) {
    .inspect:active .value { scale: 1; }
    .expanded { transform: none; }
  }
  @container (width < 390px) {
    .count { display: none; }
  }
  @media (pointer: coarse) {
    button { min-height: 42px; }
  }
  @media (forced-colors: active) {
    .track { forced-color-adjust: none; background: GrayText; color: Highlight; }
  }
</style>
