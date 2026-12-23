<script lang="ts">
  import type { AtlasBoard, AtlasProposal, AtlasUnfinished } from "../../../../shared/atlas";
  import { api, type AtlasSpace } from "../../lib/atlas/api";
  import { daysUntil, dueDistance, recentPages, stateLabel, titleOf, where } from "../../lib/atlas/labels";
  import { loadBoards, progress } from "../../lib/atlas/progress";
  import type { AtlasStore } from "../../lib/atlas/store.svelte";
  import { t } from "../../lib/i18n.svelte";
  import { relativeTime } from "../../lib/ui-polish";
  import Icon from "../Icon.svelte";
  import BoardSummary from "./BoardSummary.svelte";
  import Empty from "./Empty.svelte";
  import KindIcon from "./KindIcon.svelte";

  let {atlas}: {atlas: AtlasStore} = $props();
  let proposals = $state.raw<AtlasProposal[]>([]);
  let unfinished = $state.raw<AtlasUnfinished[]>([]);
  let boards = $state.raw<{space: AtlasSpace; board: AtlasBoard}[]>([]);
  let loaded = $state(false);
  const home = $derived(atlas.spaces[0] ?? "personal");
  const needs = $derived(unfinished.filter(i => i.state !== "running" && i.state !== "stopped"));
  const going = $derived(unfinished.filter(i => i.state === "running" || i.state === "stopped"));
  const recent = $derived(recentPages(atlas.pages, 4));
  const ahead = $derived(atlas.milestones.filter(m => m.status !== "done")
    .toSorted((a, b) => (a.due || "9999").localeCompare(b.due || "9999")).slice(0, 5));
  const nothing = $derived(!proposals.length && !unfinished.length && !recent.length && !boards.length);
  const entryOf = (p: AtlasProposal) => atlas.pages.find(e => e.space === p.space && e.path === p.path);

  async function load() {
    // Suggestions and unfinished work belong to this computer, not to the server.
    const local = atlas.spaces.filter(s => s !== "server");
    try {
      const [suggested, work] = await Promise.all([
        Promise.all(local.map(space => api("atlas.proposals.list", {space}))),
        api("atlas.unfinished", {}),
      ]);
      proposals = suggested.flatMap(r => r.proposals);
      unfinished = work.items;
      const found = await Promise.all(atlas.spaces.map(async space =>
        (await loadBoards(space, atlas.entries(space))).map(board => ({space, board}))));
      // The board with the most work going on comes first.
      const going = (board: AtlasBoard) => board.cards.filter(card =>
        ["active", "review"].includes(board.columns.find(c => c.id === card.status)?.role ?? "")).length;
      boards = found.flat().toSorted((a, b) => going(b.board) - going(a.board));
      loaded = true;
    } catch (error) {
      atlas.fail(error);
    }
  }
  // A new tree means something was written, so suggestions may have come or gone.
  $effect(() => { void atlas.trees.project; void atlas.trees.personal; void atlas.trees.server; void load(); });
  async function review(proposal: AtlasProposal) {
    const entry = entryOf(proposal);
    if (!entry) return;
    await atlas.open(entry, proposal.space);
    const doc = atlas.doc;
    if (!doc) return;
    await doc.suggestions();
    doc.review = doc.proposals.find(p => p.id === proposal.id);
  }
  function apply(item: AtlasUnfinished) {
    if (item.sandboxId) void api("sandboxes.apply", {id: item.sandboxId}).then(load).catch(atlas.fail);
  }
  function openBoard(space: AtlasSpace, path: string) {
    const entry = atlas.entries(space).find(e => e.path === path);
    if (entry) void atlas.open(entry, space);
  }
</script>

{#snippet work(item: AtlasUnfinished)}
  <li class="at-card task" class:wants={item.state === "waiting"}>
    <button type="button" class="what" onclick={() => void atlas.chat.open(item.sessionId)}>
      <span class="glyph" aria-hidden="true"><Icon name="chat" size={18}/></span>
      <span class="words">
        <span class="name">{item.title}</span>
        <span class="facts">
          <span>{stateLabel(item.state)}</span>
          <span class="aside">{relativeTime(item.updatedAt)}</span>
          {#if item.where}<span class="aside">{item.where}</span>{/if}
        </span>
      </span>
    </button>
    {#if item.state === "waiting"}
      <button type="button" class="st-btn" onclick={() => void atlas.chat.open(item.sessionId)}>{t("Review")}</button>
    {:else if item.state === "unapplied" && item.sandboxId}
      <button type="button" class="st-btn" onclick={() => apply(item)}>{t("Apply changes")}</button>
    {:else if item.state !== "running"}
      <button type="button" class="st-btn" onclick={() => void atlas.chat.open(item.sessionId, true)}>{t("Continue")}</button>
    {/if}
  </li>
{/snippet}

<div class="at-scroll">
  <div class="home">
    <h1 class="at-title">{atlas.name(home)}</h1>
    {#if proposals.length || needs.length}
      <h2 class="at-heading">{t("Needs you")}</h2>
      <ul class="tasks">
        {#each proposals as proposal (proposal.id)}
          {@const entry = entryOf(proposal)}
          <li class="at-card task suggestion">
            <button type="button" class="what" onclick={() => void review(proposal)}>
              <KindIcon entry={entry ?? {kind: "page"}} size="tile"/>
              <span class="words">
                <span class="name">{entry ? titleOf(entry.title) : proposal.path}</span>
                <span class="meta">{t("The agent suggests a change")}{proposal.summary ? `: ${proposal.summary}` : ""}</span>
              </span>
            </button>
            <button type="button" class="st-btn st-btn--primary" onclick={() => void review(proposal)}>{t("Review")}</button>
          </li>
        {/each}
        {#each needs as item (item.sessionId)}{@render work(item)}{/each}
      </ul>
    {/if}
    {#if going.length}
      <h2 class="at-heading">{t("In progress")}</h2>
      <ul class="tasks">{#each going as item (item.sessionId)}{@render work(item)}{/each}</ul>
    {/if}
    {#if recent.length}
      <h2 class="at-heading">{t("Continue")}</h2>
      <div class="pages">
        {#each recent as page (`${page.space}:${page.path}`)}
          {@const above = where(atlas, page.space, page.path)}
          <button type="button" class="at-card page" onclick={() => void atlas.open(page, page.space)}>
            <KindIcon entry={page} size="tile"/>
            <span class="title">{titleOf(page.title)}</span>
            <span class="excerpt">{page.excerpt}</span>
            <span class="foot">
              {#if above}<span class="above">{above}</span>{/if}
              <span>{page.updated ? relativeTime(page.updated) : ""}</span>
            </span>
          </button>
        {/each}
      </div>
    {/if}
    <div class="two">
      {#if boards.length}
        <section>
          <h2 class="at-heading">{t("Boards")}</h2>
          <div class="stack">
            {#each boards as {space, board} (`${space}:${board.path}`)}
              <BoardSummary {board} onOpen={() => openBoard(space, board.path)}/>
            {/each}
          </div>
        </section>
      {/if}
      {#if ahead.length}
        <section>
          <h2 class="at-heading">{t("Milestones")}</h2>
          <ul class="at-card at-list">
            {#each ahead as m (`${m.space}:${m.path}`)}
              {@const count = progress(boards.filter(b => b.space === m.space).map(b => b.board), m.title)}
              <li>
                <button type="button" class="milestone" onclick={() => void atlas.open(m, m.space)}>
                  <KindIcon entry={m}/>
                  <span class="name">{titleOf(m.title)}</span>
                  {#if m.due}<span class="due" class:late={(daysUntil(m.due) ?? 0) < 0}>{dueDistance(m.due)}</span>{/if}
                  {#if count.total}
                    <span class="count"><progress max={count.total} value={count.done} aria-label={t("Progress")}></progress>{t("{0} of {1}", [count.done, count.total])}</span>
                  {/if}
                </button>
              </li>
            {/each}
          </ul>
        </section>
      {/if}
    </div>
    {#if loaded && nothing}
      <Empty icon="file" text={t("Write notes and plans here. They are files next to your code, so agents read them too.")}>
        <button type="button" class="st-btn st-btn--primary" onclick={() => void atlas.draft()}>{t("New page")}</button>
      </Empty>
    {/if}
  </div>
</div>

<style>
  .home { width: min(100%, calc(980px + 2 * var(--at-gutter))); margin: 0 auto; padding: 48px var(--at-gutter) 96px; container-type: inline-size; }
  .tasks { display: grid; gap: 8px; margin: 0; padding: 0; list-style: none; }
  .task { display: flex; flex-wrap: wrap; align-items: center; gap: 8px 12px; padding: 10px 14px 10px 10px; }
  .task.suggestion { background: color-mix(in srgb, var(--primary) 12%, var(--bg)); box-shadow: inset 0 0 0 1px color-mix(in srgb, var(--primary) 30%, transparent); }
  .task.wants { background: color-mix(in srgb, var(--flame-need) 12%, var(--bg)); box-shadow: inset 0 0 0 1px color-mix(in srgb, var(--flame-need) 30%, transparent); }
  .what { display: flex; flex: 1 1 240px; align-items: center; gap: 12px; min-width: 0; min-height: 40px; border-radius: calc(8px * var(--round)); text-align: start; }
  .glyph { display: grid; flex: none; place-items: center; width: 34px; height: 34px; border-radius: calc(9px * var(--round)); background: var(--line-strong); color: var(--text-2); }
  .words { display: grid; min-width: 0; }
  .name { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; font-size: 14px; font-weight: 600; color: var(--text); }
  .meta { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; font-size: 12.5px; color: var(--text-2); }
  .facts { display: flex; gap: 10px; min-width: 0; overflow: hidden; white-space: nowrap; font-size: 12.5px; color: var(--text-2); }
  .facts > :last-child { min-width: 0; overflow: hidden; text-overflow: ellipsis; }
  .aside { color: var(--muted); }

  .pages { display: grid; grid-template-columns: repeat(4, minmax(0, 1fr)); gap: 12px; }
  .page { display: flex; flex-direction: column; align-items: flex-start; gap: 8px; min-width: 0; padding: 14px 16px 12px; text-align: start; }
  .title { display: -webkit-box; -webkit-box-orient: vertical; -webkit-line-clamp: 2; line-clamp: 2; overflow: hidden; margin-top: 2px; font-size: 15px; font-weight: 600; line-height: 1.35; color: var(--text); overflow-wrap: anywhere; }
  .excerpt { display: -webkit-box; flex: none; -webkit-box-orient: vertical; -webkit-line-clamp: 3; line-clamp: 3; overflow: hidden; font-size: 13px; line-height: 1.55; color: var(--text-2); overflow-wrap: anywhere; }
  .foot { display: flex; justify-content: space-between; gap: 8px; width: 100%; margin-top: auto; padding-top: 4px; font-size: 12px; color: var(--muted); white-space: nowrap; }
  .foot span:last-child { margin-inline-start: auto; }
  .above { min-width: 0; overflow: hidden; text-overflow: ellipsis; }

  .two { display: grid; grid-template-columns: repeat(auto-fit, minmax(min(100%, 340px), 1fr)); align-items: start; gap: 0 24px; }
  .stack { display: grid; gap: 12px; }
  .two .at-list > li { padding: 0; }
  .milestone { display: grid; grid-template-columns: 18px minmax(0, 1fr) auto; align-items: center; gap: 6px 10px; width: 100%; padding: 14px 16px; border-radius: calc(12px * var(--round)); text-align: start; }
  .milestone:hover { background: var(--at-card-hover); }
  .due { grid-column: 3; font-size: 12.5px; color: var(--muted); white-space: nowrap; }
  .due.late { color: var(--warning); }
  .count { display: flex; grid-column: 2 / -1; align-items: center; gap: 10px; font-size: 12px; color: var(--muted); }
  .count progress { max-width: none; }
  /* Four pages make one full row or two, never a row with a hole. */
  @container (width < 900px) { .pages { grid-template-columns: repeat(2, minmax(0, 1fr)); } }
  @container (width < 440px) { .pages { grid-template-columns: minmax(0, 1fr); } }
</style>
