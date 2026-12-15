<script lang="ts">
  import { shortTokens } from "../../lib/context-meter.svelte";
  import { i18n, t } from "../../lib/i18n.svelte";
  import { type NewSessionTask, RECENT_STATUS, taskAge } from "../../lib/new-session";

  interface Props {
    tasks: NewSessionTask[];
    onSelectTask: (id: string) => void;
  }

  type RangeKey = "7d" | "30d" | "all";

  let { tasks, onSelectTask }: Props = $props();
  let range = $state<RangeKey>("30d");
  let attentionOnly = $state(false);

  const COLS = 18;
  const ROWS = 5;
  const TOTAL_DAYS = COLS * ROWS; // 90-day luminous mosaic
  const DAY_MS = 86_400_000;

  const rangeDays = $derived(range === "7d" ? 7 : range === "30d" ? 30 : TOTAL_DAYS);

  const filteredTasks = $derived.by(() => {
    if (range === "all") return tasks;
    const cutoff = Date.now() - rangeDays * DAY_MS;
    return tasks.filter((task) => {
      const ms = Date.parse(task.updatedAt);
      return Number.isFinite(ms) && ms >= cutoff;
    });
  });

  const cells = $derived.by(() => {
    const counts = new Array<number>(TOTAL_DAYS).fill(0);
    const today = new Date();
    today.setHours(0, 0, 0, 0);
    const todayMs = today.getTime();

    for (const task of tasks) {
      if (!task.updatedAt) continue;
      const ms = Date.parse(task.updatedAt);
      if (!Number.isFinite(ms)) continue;
      const day = new Date(ms);
      day.setHours(0, 0, 0, 0);
      const diff = Math.round((todayMs - day.getTime()) / DAY_MS);
      if (diff >= 0 && diff < TOTAL_DAYS) {
        const idx = TOTAL_DAYS - 1 - diff;
        counts[idx] = (counts[idx] ?? 0) + 1;
      }
    }

    const fmt = new Intl.DateTimeFormat(i18n.locale, { day: "numeric", month: "short" });
    const maxCount = Math.max(1, ...counts);
    return counts.map((count, index) => {
      const daysAgo = TOTAL_DAYS - 1 - index;
      const inRange = daysAgo < rangeDays;
      const dateLabel = fmt.format(new Date(todayMs - daysAgo * DAY_MS));
      let level = 0;
      if (count > 0) {
        const ratio = count / maxCount;
        level = ratio >= 0.75 ? 4 : ratio >= 0.45 ? 3 : ratio >= 0.2 ? 2 : 1;
      }
      return { level, count, inRange, label: `${dateLabel} · ${count}` };
    });
  });

  const activeDays = $derived(cells.filter((cell) => cell.inRange && cell.level > 0).length);
  const streak = $derived.by(() => {
    let count = 0;
    for (let i = cells.length - 1; i >= 0; i--) {
      if ((cells[i]?.count ?? 0) > 0) count += 1;
      else if (i < cells.length - 1) break;
    }
    return count;
  });

  const totalTokens = $derived(
    filteredTasks.reduce((sum, task) => sum + (typeof task.tokens === "number" ? task.tokens : 0), 0),
  );
  const totalMessages = $derived(
    filteredTasks.reduce(
      (sum, task) => sum + (typeof task.messageCount === "number" ? task.messageCount : 0),
      0,
    ),
  );
  const doneCount = $derived(filteredTasks.filter((task) => task.status === "done").length);
  const attentionTasks = $derived(
    tasks.filter((task) => RECENT_STATUS[task.status].needsAttention),
  );
  const visibleSessions = $derived((attentionOnly ? attentionTasks : tasks).slice(0, 4));

  $effect(() => {
    if (attentionTasks.length === 0) attentionOnly = false;
  });
</script>

{#if tasks.length > 0}
<div class="prism-studio">
  <div class="studio-bento">
    <div class="studio-left">
      <div class="studio-kicker">
        <span class="studio-title">{t("Activity")}</span>
        <div class="studio-ranges" role="group" aria-label={t("Activity")}>
          {#each [["7d", "7d"], ["30d", "30d"], ["all", t("All")]] as [key, label] (key)}
            <button
              type="button"
              class="range-pill"
              class:is-on={range === key}
              aria-pressed={range === key}
              onclick={() => (range = key as RangeKey)}
            >
              {label}
            </button>
          {/each}
        </div>
      </div>

      <div class="studio-grid">
        {#each cells as cell, index (index)}
          <span
            class="cell"
            class:is-muted={!cell.inRange}
            data-level={cell.level}
            title={cell.label}
          ></span>
        {/each}
      </div>

      <div class="studio-summary">
        <div class="studio-headline">
          {#if totalTokens > 0}
            <strong>{shortTokens(totalTokens)}</strong>
            <span>{t("tokens")}</span>
          {:else}
            <strong>{filteredTasks.length}</strong>
            <span>{t("Recent sessions")}</span>
          {/if}
        </div>
        <div class="studio-meta">
          <span><strong>{activeDays}</strong> {t("active days")}</span>
          {#if totalMessages > 0}
            <span class="sep">·</span>
            <span><strong>{totalMessages}</strong> {t("messages")}</span>
          {/if}
          {#if doneCount > 0}
            <span class="sep">·</span>
            <span><strong>{doneCount}</strong> {t("done")}</span>
          {/if}
          {#if streak > 1}
            <span class="sep">·</span>
            <span>{streak}d</span>
          {/if}
        </div>
      </div>
    </div>

    <div class="studio-right">
      <div class="studio-kicker">
        <span class="studio-title">{t("Recent sessions")}</span>
        <div class="studio-right-meta">
          {#if attentionTasks.length > 0}
            <button
              type="button"
              class="range-pill is-warn"
              class:is-on={attentionOnly}
              aria-pressed={attentionOnly}
              onclick={() => (attentionOnly = !attentionOnly)}
            >
              {t("Needs attention")} {attentionTasks.length}
            </button>
          {:else}
            <span class="studio-count">{tasks.length}</span>
          {/if}
        </div>
      </div>

      <div class="studio-list">
          {#each visibleSessions as task (task.id)}
            <button class="studio-task" type="button" onclick={() => onSelectTask(task.id)}>
              <span class="studio-dot" data-status={task.status} aria-hidden="true"></span>
              <span class="studio-task-title">{task.title}</span>
              <span class="studio-task-age">{taskAge(task.updatedAt)}</span>
            </button>
          {/each}
      </div>
    </div>
  </div>
</div>
{/if}

<style>
  .prism-studio {
    margin-bottom: 12px;
  }

  .studio-bento {
    display: grid;
    grid-template-columns: minmax(0, 1.38fr) minmax(0, 1fr);
    border-radius: 16px;
    background: light-dark(var(--surface), rgba(15, 17, 25, 0.82));
    backdrop-filter: blur(18px);
    box-shadow:
      inset 0 1px 0 rgba(255, 255, 255, 0.09),
      0 0 0 1px rgba(218, 228, 255, 0.11),
      0 20px 52px -22px rgba(0, 0, 0, 0.78);
    overflow: hidden;
  }

  .studio-left,
  .studio-right {
    display: flex;
    flex-direction: column;
    gap: 12px;
    padding: 15px 17px 14px;
    min-width: 0;
  }

  .studio-left {
    border-right: 1px solid rgba(218, 228, 255, 0.08);
  }

  .studio-kicker {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    min-height: 22px;
  }

  .studio-title {
    color: var(--text-2);
    font-size: 12px;
    font-weight: 600;
  }

  .studio-count {
    color: var(--muted);
    font-size: 11.5px;
    font-variant-numeric: tabular-nums;
  }

  .studio-ranges,
  .studio-right-meta {
    display: inline-flex;
    align-items: center;
    gap: 3px;
  }

  .range-pill {
    height: 21px;
    padding: 0 7px;
    border-radius: 6px;
    color: var(--muted);
    font-size: 11px;
    font-weight: 500;
    transition: background 140ms var(--ease), color 140ms var(--ease);
  }

  .range-pill:hover {
    background: rgba(218, 228, 255, 0.07);
    color: var(--text);
  }

  .range-pill.is-on {
    background: rgba(139, 92, 246, 0.18);
    color: #dcd1ff;
    box-shadow: inset 0 0 0 1px rgba(165, 138, 248, 0.34);
  }

  .range-pill.is-warn.is-on {
    background: rgba(242, 184, 75, 0.16);
    color: #f8d486;
    box-shadow: inset 0 0 0 1px rgba(242, 184, 75, 0.36);
  }

  .studio-grid {
    display: grid;
    grid-template-columns: repeat(18, minmax(0, 1fr));
    gap: 4px;
  }

  .studio-grid .cell {
    aspect-ratio: 1;
    border-radius: 3.5px;
    background: rgba(218, 228, 255, 0.055);
    transition: transform 140ms var(--ease), opacity 140ms var(--ease);
  }

  .studio-grid .cell.is-muted {
    opacity: 0.35;
  }

  .studio-grid .cell[data-level="1"] {
    background: rgba(114, 96, 208, 0.44);
  }

  .studio-grid .cell[data-level="2"] {
    background: rgba(132, 114, 232, 0.68);
  }

  .studio-grid .cell[data-level="3"] {
    background: rgba(154, 136, 248, 0.86);
    box-shadow: 0 0 8px rgba(139, 92, 246, 0.34);
  }

  .studio-grid .cell[data-level="4"] {
    background: #89b9ff;
    box-shadow: 0 0 10px rgba(102, 157, 246, 0.54);
  }

  .studio-summary {
    display: flex;
    flex-direction: column;
    gap: 3px;
    margin-top: auto;
    padding-top: 2px;
  }

  .studio-headline {
    display: flex;
    align-items: baseline;
    gap: 6px;
    color: var(--text-2);
    font-size: 13px;
  }

  .studio-headline strong {
    color: var(--text);
    font-size: 19px;
    font-weight: 600;
    letter-spacing: -0.025em;
    font-variant-numeric: tabular-nums;
  }

  .studio-meta {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 5px;
    color: var(--muted);
    font-size: 11.5px;
    font-variant-numeric: tabular-nums;
  }

  .studio-meta strong {
    color: var(--text-2);
    font-weight: 600;
  }

  .sep {
    opacity: 0.45;
  }

  .studio-list {
    display: flex;
    flex-direction: column;
    gap: 4px;
  }

  .studio-task {
    display: flex;
    align-items: center;
    gap: 8px;
    min-height: 31px;
    padding: 0 9px;
    border-radius: 8px;
    background: rgba(255, 255, 255, 0.025);
    box-shadow: inset 0 0 0 1px rgba(218, 228, 255, 0.05);
    color: var(--text-2);
    font-size: 12.5px;
    text-align: left;
    transition:
      background 140ms var(--ease),
      color 140ms var(--ease),
      box-shadow 140ms var(--ease);
  }

  .studio-task:hover {
    background: rgba(102, 157, 246, 0.11);
    box-shadow: inset 0 0 0 1px rgba(102, 157, 246, 0.24);
    color: var(--text);
  }

  .studio-dot {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    flex: none;
    background: var(--muted);
  }

  .studio-dot[data-status="done"] {
    background: var(--success);
  }

  .studio-dot[data-status="working"] {
    background: var(--primary);
    box-shadow: 0 0 6px var(--primary);
  }

  .studio-dot[data-status="error"] {
    background: var(--error);
  }

  .studio-dot[data-status="waiting"],
  .studio-dot[data-status="review"] {
    background: var(--warning);
  }

  .studio-task-title {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .studio-task-age {
    flex: none;
    color: var(--muted);
    font-size: 11px;
    font-variant-numeric: tabular-nums;
  }

  @media (max-height: 600px) {
    .studio-left, .studio-right { gap: 7px; padding-block: 9px; }
    .studio-list { max-block-size: 88px; overflow-y: auto; overscroll-behavior: contain; }
    .studio-task { flex: none; }
  }

  @media (max-width: 720px) {
    .studio-bento {
      grid-template-columns: 1fr;
    }
    .studio-left {
      border-right: 0;
      border-bottom: 1px solid rgba(218, 228, 255, 0.08);
    }
  }
</style>
