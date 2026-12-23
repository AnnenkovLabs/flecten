<script lang="ts">
  import type { AtlasTrashItem } from "../../../../shared/atlas";
  import { restore } from "../../lib/atlas/actions";
  import { api, type AtlasSpace } from "../../lib/atlas/api";
  import { titleOf } from "../../lib/atlas/labels";
  import type { AtlasStore } from "../../lib/atlas/store.svelte";
  import { parentDir } from "../../lib/atlas/tree";
  import { t } from "../../lib/i18n.svelte";
  import { relativeTime } from "../../lib/ui-polish";
  import Empty from "./Empty.svelte";
  import KindIcon from "./KindIcon.svelte";

  let {atlas}: {atlas: AtlasStore} = $props();
  let items = $state.raw<(AtlasTrashItem & {space: AtlasSpace})[]>();
  async function load() {
    try {
      const lists = await Promise.all(atlas.spaces.map(async space =>
        (await api("atlas.trash.list", {space})).items.map(item => ({...item, space}))));
      items = lists.flat().sort((a, b) => b.deletedAt.localeCompare(a.deletedAt));
    } catch (error) {
      atlas.fail(error);
    }
  }
  $effect(() => { void atlas.trees.project; void atlas.trees.personal; void atlas.trees.server; void load(); });
  async function back(space: AtlasSpace, id: string) {
    if (await restore(atlas, space, id)) await load();
  }
  // Card files live in folders of their own; the place a person knows is the board.
  const place = (item: AtlasTrashItem & {space: AtlasSpace}) =>
    [atlas.name(item.space), item.kind === "card" || item.kind === "board" ? t("Board") : parentDir(item.path)]
      .filter(Boolean).join(" / ");
</script>

<div class="at-scroll">
  <div class="at-column">
    <h1 class="at-title">{t("Trash")}</h1>
    {#if items?.length}
      <ul class="at-card at-list">
        {#each items as item (`${item.space}:${item.id}`)}
          <li>
            <KindIcon entry={{kind: item.kind === "card" ? "board" : item.kind}} size="tile"/>
            <span class="what"><span class="at-name">{titleOf(item.title)}</span><span class="at-meta">{place(item)} · {relativeTime(item.deletedAt)}</span></span>
            <button type="button" class="st-btn" onclick={() => void back(item.space, item.id)}>{t("Restore")}</button>
          </li>
        {/each}
      </ul>
    {:else if items}
      <Empty icon="trash" text={t("Deleted pages, boards and tasks wait here until you restore them.")}/>
    {/if}
  </div>
</div>

<style>
  .what { display: grid; flex: 1 1 200px; min-width: 0; overflow-wrap: anywhere; font-size: 14px; }
  .what .at-name { font-weight: 600; }
</style>
