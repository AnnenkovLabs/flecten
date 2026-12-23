<script lang="ts">
  import type { TaskProgress, TaskProgressView } from "../../../shared/task-progress";
  import { t } from "../lib/i18n.svelte";
  import { type progressCount, progressTime, remainingTime } from "../lib/run/progress-labels";
  import Icon from "./Icon.svelte";

  let { id, snapshot, projected, now, label, count }: {
    id: string;
    snapshot: TaskProgress;
    projected: TaskProgressView;
    now: number;
    label: string;
    count: ReturnType<typeof progressCount>;
  } = $props();

  const retry = $derived(snapshot.attention?.kind === "retrying" && snapshot.attention.until);
  const reviewing = $derived(snapshot.phase === "reviewing" || snapshot.reviewed);
</script>

{#snippet gate(name: string, passed: boolean, failed = false)}
  <div class="row">
    <dt>{name}</dt>
    <dd class:passed class:failed>
      {#if passed}<Icon name="check" size={13} stroke={2.3} />{/if}
      {passed ? t("Passed") : failed ? t("Failed") : t("Not confirmed")}
    </dd>
  </div>
{/snippet}

<div class="details" role="tooltip" {id}>
  <header>{snapshot.status === "complete" ? label : snapshot.basis === "model" ? t("Agent estimate") : t("Estimated progress")}</header>
  {#if snapshot.step}<p>{snapshot.step}</p>{/if}
  <dl>
    {#if count}<div class="row"><dt>{count.label}</dt><dd>{count.count}</dd></div>{/if}
    <div class="row"><dt>{t("Active time")}</dt><dd>{progressTime(projected.elapsedMs)}</dd></div>
    {#if retry && retry > now}
      <div class="row"><dt>{t("Next attempt")}</dt><dd>{progressTime(retry - now)}</dd></div>
    {:else if projected.eta}
      <div class="row"><dt>{t("Until review")}</dt><dd>{remainingTime(projected.eta)}</dd></div>
    {/if}
  </dl>
  {#if snapshot.check !== "absent" || reviewing}
    <dl>
      {#if snapshot.check !== "absent"}
        {@render gate(t("Final check"), snapshot.check === "passed", snapshot.check === "failed")}
      {/if}
      {#if reviewing}
        {@render gate(t("Twin review"), snapshot.reviewed)}
      {/if}
    </dl>
  {/if}
</div>

<style>
  .details {
    position: absolute;
    z-index: 2;
    right: 0;
    bottom: 100%;
    width: min(300px, 100%);
    max-height: min(320px, 48vh);
    overflow: auto;
    padding: 14px 16px;
    border: 1px solid var(--line-strong);
    border-radius: calc(14px * var(--round));
    background: var(--raised);
    box-shadow: inset 0 1px rgb(255 255 255 / 5%), 0 10px 30px rgb(0 0 0 / 20%);
    color: var(--text);
    font-size: 12px;
    line-height: 1.45;
    overflow-wrap: anywhere;
    animation: appear 160ms var(--ease);
    transform-origin: bottom right;
  }
  header { font-size: 13px; font-weight: 600; }
  dl { display: grid; gap: 6px; margin: 10px 0 0; }
  dl + dl { border-top: 1px solid var(--line); padding-top: 10px; }
  .row, dd { display: flex; align-items: center; gap: 5px; }
  .row { justify-content: space-between; color: var(--text-2); }
  dd { margin: 0; color: var(--text); font-weight: 550; text-align: right; }
  p { margin: 6px 0 0; color: var(--text-body); }
  .passed { color: var(--success); }
  .failed { color: var(--error); }
  @keyframes appear {
    from { opacity: 0; transform: scale(.98) translateY(3px); }
  }
  @media (prefers-reduced-motion: reduce) {
    .details { animation: none; }
  }
</style>
