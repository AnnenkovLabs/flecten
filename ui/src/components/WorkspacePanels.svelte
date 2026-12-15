<script lang="ts">
  import { t } from "../lib/i18n.svelte";
  import Icon from "./Icon.svelte";
  import type { KanbanStore } from "../lib/kanban/store.svelte";
  import type { ReviewStore } from "../lib/review/store.svelte";
  import type { RunStore } from "../lib/run.svelte";
  import type KanbanPanelComponent from "./kanban/KanbanPanel.svelte";
  import type ReviewPanelComponent from "./review/ReviewPanel.svelte";
  import type TwinPanelComponent from "./twin/TwinPanel.svelte";

  interface Props {
    panel: "twin" | "kanban" | "review" | null;
    run: RunStore;
    kanban: KanbanStore;
    review: ReviewStore;
    onClose: () => void;
  }

  let { panel, run, kanban, review, onClose }: Props = $props();

  let TwinPanel = $state<typeof TwinPanelComponent | null>(null);
  let KanbanPanel = $state<typeof KanbanPanelComponent | null>(null);
  let ReviewPanel = $state<typeof ReviewPanelComponent | null>(null);
  let failed = $state(false);
  const panelName = $derived(panel === "twin" ? "Twin" : panel === "kanban" ? t("Kanban") : t("Code review"));

  $effect(() => {
    failed = false;
    let active = true;
    const handleFailure = () => { if (active) failed = true; };
    if (panel === "twin" && !TwinPanel) {
      void import("./twin/TwinPanel.svelte").then((m) => (TwinPanel = m.default)).catch(handleFailure);
    } else if (panel === "kanban" && !KanbanPanel) {
      void import("./kanban/KanbanPanel.svelte").then((m) => (KanbanPanel = m.default)).catch(handleFailure);
    } else if (panel === "review" && !ReviewPanel) {
      void import("./review/ReviewPanel.svelte").then((m) => (ReviewPanel = m.default)).catch(handleFailure);
    }
    return () => { active = false; };
  });
</script>

{#if panel === "twin" && TwinPanel}
  <TwinPanel twin={run.twin} {run} {onClose} />
{:else if panel === "kanban" && KanbanPanel}
  <KanbanPanel {kanban} {run} {onClose} />
{:else if panel === "review" && ReviewPanel}
  <ReviewPanel {review} {run} {onClose} />
{:else if panel}
  <div class="panel-placeholder">
    {#if failed}
      <div class="panel-error feedback-surface" data-feedback="error">
        <p role="alert">{t("Could not open panel: {0}", [panelName])}</p>
        <button class="st-btn" type="button" onclick={onClose}>{t("Close")}</button>
      </div>
    {:else}
      <p class="panel-loading" role="status"><Icon name="layers" size={16} />{t("Opening panel: {0}", [panelName])}</p>
    {/if}
  </div>
{/if}

<style>
  .panel-placeholder { display: grid; place-items: center; flex: 1; padding: 16px; }
  .panel-loading { display: flex; align-items: center; gap: 8px; color: var(--muted); font-size: 13px; }
  .panel-error { display: grid; justify-items: start; gap: 8px; padding: 14px; max-inline-size: 100%; overflow-wrap: anywhere; }
  p { margin: 0; }
</style>
