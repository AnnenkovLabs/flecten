<script lang="ts">
  import { onMount } from "svelte";
  import { t } from "../lib/i18n.svelte";
  import { timeText } from "../lib/schedule-when";
  import { schedules } from "../lib/schedules.svelte";
  import { formatLiveDuration } from "../lib/agent";
  import { planReview } from "../lib/plan-review.svelte";
  import { requestAgent } from "../lib/desktop";
  import { budgetMeters, budgetTone, spentSoFar } from "../lib/run/budget";
  import { useChat } from "../lib/run/chat-scope";
  import { stopJob } from "../lib/run/intents";
  import { toast } from "../lib/toast.svelte";
  import type { AgentBudget, AgentJob } from "../lib/types";
  import Icon from "./Icon.svelte";

  let { jobs, budget, persistentSince, planning, chat }: {
    jobs: AgentJob[];
    budget: AgentBudget | null;
    /** Start of a working Persistent run. Nobody waits for it, so its price stays in sight. */
    persistentSince: number | undefined;
    /** Id of the chat that is in plan mode. */
    planning?: string | undefined;
    /** Id of the shown chat. */
    chat: string | undefined;
  } = $props();

  const side = useChat();
  const wake = $derived(chat ? schedules.wakeOf(chat) : undefined);
  onMount(() => schedules.follow());

  // While a plan waits, its own row speaks for it.
  const planMark = $derived(planReview.waitingIn(chat) ? undefined : planning);
  const running = $derived(jobs.filter((job) => job.status === "running"));
  const meters = $derived(budget ? budgetMeters(budget) : []);
  const tone = $derived(budget ? budgetTone(budget, meters) : "ok");
  const warningMeters = $derived(meters.filter((meter) => meter.ratio >= 0.8 || meter.kind === budget?.exceeded));
  let now = $state(Date.now());

  function endPlan(sessionId: string): void {
    requestAgent({ type: "plan.set", sessionId, active: false }, 10_000).catch((error: unknown) =>
      toast.error(error instanceof Error ? error.message : String(error)),
    );
  }

  $effect(() => {
    if (running.length === 0 && persistentSince === undefined) return;
    now = Date.now();
    const timer = setInterval(() => (now = Date.now()), 1000);
    return () => clearInterval(timer);
  });
</script>

{#if running.length > 0 || tone !== "ok" || persistentSince !== undefined || planMark || wake}
  <div class="strip" role="group" aria-label={t("Background commands and run budget")}>
    {#if planMark}
      <div class="plan" data-tooltip={t("Nothing is changed until you approve a plan")}>
        <Icon name="tasks" size={13} />
        {t("Planning")}
        <button type="button" onclick={() => endPlan(planMark)}>{t("End")}</button>
      </div>
    {/if}
    {#if wake}
      <div class="wake" data-tooltip={wake.prompt}>
        <Icon name="clock" size={13} />
        <span class="job-time">{t("Continues at {0}", [timeText(wake.nextRun as string)])}</span>
        <span class="wake-reason">{wake.title}</span>
        <button class="job-stop" type="button" aria-label={t("Cancel wake-up")} data-tooltip={t("Cancel")}
          onclick={() => void schedules.remove(wake.id)}>
          <Icon name="x" size={12} />
        </button>
      </div>
    {/if}
    {#if persistentSince !== undefined}
      <div class="spent" data-tooltip={t("Time and spend so far")}>
        <Icon name="hourglass" size={13} />
        {spentSoFar(now - persistentSince, budget)}
      </div>
    {/if}
    {#each running as job (job.id)}
      <div class="job" data-tooltip={`${job.command}\n${job.cwd}`}>
        <span class="job-dot" aria-hidden="true"></span>
        <code class="job-command">{job.command}</code>
        <span class="job-time">{formatLiveDuration(now - job.startedAt)}</span>
        <button
          class="job-stop"
          type="button"
          aria-label={t("Stop background command {0}", [job.command])}
          data-tooltip={t("Stop")}
          onclick={() => stopJob(side?.id, job.id)}
        >
          <Icon name="stop" size={12} />
        </button>
      </div>
    {/each}
    {#if tone !== "ok"}
      <details
        class="budget"
        class:is-warn={tone === "warn"}
        class:is-over={tone === "over"}
      >
        <summary>{tone === "over" ? t("Limit reached") : t("Near limit")}</summary>
        <div class="budget-details">
          {#each warningMeters as meter (meter.kind)}
            <span class="meter">
              <span class="meter-track" aria-hidden="true">
                <span class="meter-fill" style:width={`${Math.round(meter.ratio * 100)}%`}></span>
              </span>
              {meter.label}
            </span>
          {/each}
        </div>
      </details>
    {/if}
  </div>
{/if}

<style>
  .strip {
    position: relative;
    z-index: 1;
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
    width: 100%;
    max-width: calc(var(--content-w) + 56px);
    margin: 0 auto;
    padding: 6px 28px 0;
  }

  .job,
  .plan,
  .wake,
  .spent,
  .budget {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
    min-height: 32px;
    padding: 0 4px 0 12px;
    border: 1px solid var(--line-strong);
    border-radius: 999px;
    background: var(--surface);
    color: var(--text-body);
    font-size: 12px;
  }

  .spent {
    padding-right: 12px;
    color: var(--muted);
    font-variant-numeric: tabular-nums;
  }

  .job,
  .wake {
    max-width: 100%;
  }

  .wake-reason {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .plan button {
    min-height: 28px;
    padding: 0 10px;
    border-radius: 999px;
    color: var(--muted);
    transition:
      background-color var(--t-touch) var(--ease),
      color var(--t-touch) var(--ease),
      scale var(--t-touch) var(--ease);
  }

  .plan button:hover {
    background: var(--raised-hover);
    color: var(--text);
  }

  .plan button:active {
    scale: 0.96;
  }

  .job-dot {
    width: 7px;
    height: 7px;
    flex: none;
    border-radius: 50%;
    background: var(--success);
    animation: pulse 1.6s var(--ease) infinite;
  }

  .job-command {
    min-width: 0;
    overflow: hidden;
    font-family: var(--mono);
    font-size: 12px;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .job-time {
    flex: none;
    color: var(--muted);
    font-variant-numeric: tabular-nums;
  }

  .job-stop {
    display: grid;
    place-items: center;
    width: 28px;
    height: 28px;
    flex: none;
    border-radius: 50%;
    color: var(--muted);
    transition:
      background var(--t-touch) var(--ease),
      color var(--t-touch) var(--ease);
  }

  .job-stop:hover,
  .job-stop:focus-visible {
    background: var(--raised-hover);
    color: var(--text);
  }

  .budget {
    display: block;
    padding-right: 12px;
    color: var(--muted);
  }

  .budget[open] { border-radius: calc(12px * var(--round)); }
  .budget summary { min-height: 38px; align-content: center; cursor: pointer; }
  .budget-details { display: flex; flex-wrap: wrap; gap: 8px 14px; padding-block: 2px 10px; }

  .budget.is-warn {
    border-color: color-mix(in srgb, var(--warning) 45%, transparent);
    color: var(--warning);
  }

  .budget.is-over {
    border-color: color-mix(in srgb, var(--error) 45%, transparent);
    color: var(--error);
  }

  .meter {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    white-space: nowrap;
    font-variant-numeric: tabular-nums;
  }

  .meter-track {
    position: relative;
    width: 28px;
    height: 4px;
    overflow: hidden;
    border-radius: 999px;
    background: var(--line-strong);
  }

  .meter-fill {
    position: absolute;
    inset: 0 auto 0 0;
    border-radius: inherit;
    background: currentColor;
  }

  @keyframes pulse {
    50% {
      opacity: 0.35;
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .job-dot {
      animation: none;
    }
  }
</style>
