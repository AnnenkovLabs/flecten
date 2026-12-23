<script lang="ts">
  import { t } from "../lib/i18n.svelte";
  import { isBusy, phaseLabel, type Phase } from "../lib/run-machine";
  import TaskStatusIcon from "./TaskStatusIcon.svelte";

  interface Props {
    phase: Phase;
    busy: boolean;
    stopping: boolean;
    coolingDown: boolean;
    onStop: () => void;
  }

  let { phase, busy, stopping, coolingDown, onStop }: Props = $props();

  const status = $derived(busy ? "working" : phase === "failed" ? "error" : phase === "stopped" ? "stopped" : "done");
  const label = $derived(stopping ? t("Waiting for the step to finish") : phaseLabel(busy && !isBusy(phase) ? "running" : phase));
  const action = $derived(stopping ? t("Force stop agent") : t("Stop after the current step"));
</script>

<div class="session-indicator {status}" data-status={status}>
  <span role="status" class="sr-only">{label}</span>
  {#if busy}
    <button
      type="button"
      aria-label={action}
      data-tooltip={stopping ? t("Waiting for the current step to finish. Click again to stop immediately") : t("Stop after the current response or command")}
      class:stopping
      disabled={coolingDown}
      onclick={onStop}
    >
      {#if !stopping}<TaskStatusIcon status="working" size={16} />{/if}
      <span class="stop-square" aria-hidden="true"></span>
    </button>
  {:else}
    <span class="result" data-tooltip={label}>
      <TaskStatusIcon {status} size={16} />
    </span>
  {/if}
</div>

<style>
  .session-indicator {
    display: grid;
    place-items: center;
    flex: none;
    width: 16px;
    height: 28px;
    color: var(--success);
  }

  .error { color: var(--error); }
  .stopped { color: var(--warning); }
  .result { display: grid; place-items: center; height: 100%; }
  button {
    display: grid;
    place-items: center;
    width: 28px;
    height: 28px;
    margin-inline: -6px;
    border-radius: calc(7px * var(--round));
    color: var(--text);
    transition: background-color var(--t-touch) var(--ease);
  }
  button:is(:hover, :focus-visible) { background-color: var(--raised); }
  button.stopping { color: var(--error); }
  .stop-square, button :global(.task-wave) {
    grid-area: 1 / 1;
    transition: opacity var(--t-touch) var(--ease);
  }
  .stop-square {
    width: 10px;
    height: 10px;
    border-radius: 2.5px;
    background: currentColor;
    opacity: 0;
  }
  button:is(:hover, :focus-visible) :global(.task-wave) { opacity: 0; }
  button:is(:hover, :focus-visible, .stopping) .stop-square { opacity: 1; }

  @media (prefers-reduced-motion: reduce) {
    button, .stop-square, button :global(.task-wave) { transition: none; }
  }
</style>
