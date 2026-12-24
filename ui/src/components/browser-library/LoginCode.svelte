<script lang="ts">
  import { onMount } from "svelte";
  import { ask } from "../../lib/browser-library/api";
  import { problemText } from "../../lib/browser-library/load.svelte";
  import { codeGroups, secondsLeft } from "../../lib/browser-library/logins";
  import { t } from "../../lib/i18n.svelte";
  import CopyButton from "../CopyButton.svelte";

  let { id, onFail }: { id: string; onFail: () => void } = $props();
  const CIRCLE = 2 * Math.PI * 12;
  let code = $state("");
  let until = $state(0);
  let period = $state(30);
  let now = $state(Date.now());
  let error = $state("");
  let fetching = false;

  const left = $derived(secondsLeft(until, now));
  const groups = $derived(codeGroups(code));

  async function next(): Promise<void> {
    fetching = true;
    try {
      const secret = await ask("secret", { action: "logins.reveal", id, what: "code" });
      period = secret.period ?? 30;
      until = secret.until ?? 0;
      now = Date.now();
      code = secret.value;
    } catch (problem) {
      code = "";
      until = 0;
      error = problemText(problem);
      onFail();
    } finally {
      fetching = false;
    }
  }

  onMount(() => {
    void next();
    const timer = setInterval(() => {
      now = Date.now();
      if (until && now >= until && !fetching) void next();
    }, 500);
    return () => clearInterval(timer);
  });
</script>

{#if error}
  <span class="st-error" role="alert">{error}</span>
{:else if code}
  <span class="bl-code"><span>{groups[0]}</span><span>{groups[1]}</span></span>
  {#if until}
    <span class="bl-ring" role="img" aria-label={t("{0} seconds left", [left])}>
      <svg viewBox="0 0 28 28" width="28" height="28" aria-hidden="true">
        <circle cx="14" cy="14" r="12" />
        <circle class="bl-ring-left" cx="14" cy="14" r="12" stroke-dasharray={CIRCLE} stroke-dashoffset={CIRCLE * (1 - Math.min(1, left / period))} />
      </svg>
      <span aria-hidden="true">{left}</span>
    </span>
  {/if}
  <CopyButton secret text={code} label={t("Copy code")} />
{:else}
  <span class="st-hint" role="status">{t("Loading…")}</span>
{/if}

<style>
  .bl-code {
    display: inline-flex;
    gap: 0.35em;
    font-family: var(--mono);
    font-size: 26px;
    font-variant-numeric: tabular-nums;
    line-height: 1.2;
    user-select: all;
    white-space: nowrap;
  }

  .bl-ring {
    position: relative;
    display: grid;
    place-items: center;
    width: 28px;
    height: 28px;
    flex: none;
    color: var(--muted);
    font-size: 10.5px;
  }

  .bl-ring svg {
    position: absolute;
    inset: 0;
    transform: rotate(-90deg);
  }

  circle {
    fill: none;
    stroke: var(--line-strong);
    stroke-width: 2;
  }

  .bl-ring-left {
    stroke: var(--muted);
    transition: stroke-dashoffset 500ms linear;
  }

  @media (prefers-reduced-motion: reduce) {
    .bl-ring-left {
      transition: none;
    }
  }
</style>
