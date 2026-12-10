<script lang="ts">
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

  $effect(() => {
    if (panel === "twin" && !TwinPanel) {
      void import("./twin/TwinPanel.svelte").then((m) => (TwinPanel = m.default));
    } else if (panel === "kanban" && !KanbanPanel) {
      void import("./kanban/KanbanPanel.svelte").then((m) => (KanbanPanel = m.default));
    } else if (panel === "review" && !ReviewPanel) {
      void import("./review/ReviewPanel.svelte").then((m) => (ReviewPanel = m.default));
    }
  });
</script>

{#if panel === "twin" && TwinPanel}
  <TwinPanel twin={run.twin} {run} {onClose} />
{:else if panel === "kanban" && KanbanPanel}
  <KanbanPanel {kanban} {run} {onClose} />
{:else if panel === "review" && ReviewPanel}
  <ReviewPanel {review} {run} {onClose} />
{/if}
