<script lang="ts">
  import { remove, setBoardIcon } from "../../lib/atlas/actions";
  import type { AtlasStore } from "../../lib/atlas/store.svelte";
  import { trail } from "../../lib/atlas/tree";
  import KanbanPanel from "../kanban/KanbanPanel.svelte";

  let { atlas }: { atlas: AtlasStore } = $props();
  function deleteBoard() {
    const node = atlas.board ? trail(atlas.forest[atlas.space] ?? [], atlas.board).at(-1) : undefined;
    if (node) void remove(atlas, atlas.space, node);
  }
</script>

{#key atlas.board}
  <KanbanPanel kanban={atlas.kanban} run={atlas.run} milestones={atlas.milestones.filter((m) => m.space === atlas.space).map((m) => m.title)}
    icon={atlas.boardIcon} selectTitle={atlas.intent === "title"}
    onIcon={(icon) => void setBoardIcon(atlas, icon)} onDelete={deleteBoard} />
{/key}
