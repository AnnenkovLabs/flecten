<script lang="ts">
  import type { AtlasBoard } from "../../../../shared/atlas";
  import { dateLabel, daysUntil, dueDistance, statusLabel, titleOf } from "../../lib/atlas/labels";
  import { loadBoards, progress } from "../../lib/atlas/progress";
  import type { AtlasStore } from "../../lib/atlas/store.svelte";
  import { i18n, t } from "../../lib/i18n.svelte";
  import Icon from "../Icon.svelte";
  import Empty from "./Empty.svelte";
  import KindIcon from "./KindIcon.svelte";

  let {atlas}: {atlas: AtlasStore} = $props();
  let boards = $state.raw<Record<string, AtlasBoard[]>>({});
  const month = (due: string | undefined) => due?.slice(0, 7) ?? "";
  const sorted = $derived(atlas.milestones.toSorted((a, b) => (a.due ?? "").localeCompare(b.due ?? "")));
  // Dated months in order, then the undated ones.
  const months = $derived([...new Set(sorted.map(m => month(m.due)))].sort((a, b) => (a ? 0 : 1) - (b ? 0 : 1) || a.localeCompare(b)));
  function monthLabel(key: string) {
    const day = new Date(`${key}-01T00:00:00`);
    return Number.isNaN(day.getTime()) ? key : day.toLocaleDateString(i18n.locale, {month: "long", year: "numeric"});
  }
  $effect(() => {
    let active = true;
    void Promise.all(atlas.spaces.map(async space => [space, await loadBoards(space, atlas.entries(space))] as const))
      .then(result => { if (active) boards = Object.fromEntries(result); }).catch(atlas.fail);
    return () => { active = false; };
  });
</script>

<div class="at-scroll">
  <div class="at-column">
    <div class="at-row top">
      <h1 class="at-title">{t("Roadmap")}</h1>
      <button type="button" class="st-btn st-btn--primary" onclick={() => void atlas.draft({type: "milestone"})}><Icon name="plus" size={15}/>{t("New milestone")}</button>
    </div>
    {#each months as key (key)}
      <section>
        <h2>{key ? monthLabel(key) : t("No date")}</h2>
        <ol>
          {#each sorted.filter(m => month(m.due) === key) as m (`${m.space}:${m.path}`)}
            {@const count = progress(boards[m.space] ?? [], m.title)}
            {@const done = m.status === "done"}
            <li class:done>
              <button type="button" class="at-card" onclick={() => void atlas.open(m, m.space)}>
                <span class="line">
                  <KindIcon entry={m}/>
                  <span class="name">{titleOf(m.title)}</span>
                  {#if m.status}<span class="at-pill is-{m.status}">{statusLabel(m.status)}</span>{/if}
                </span>
                {#if m.due || count.total}
                  <span class="line facts">
                    {#if m.due}
                      <span>{dateLabel(m.due)}</span>
                      {#if !done}<span class="distance" class:late={(daysUntil(m.due) ?? 0) < 0}>{dueDistance(m.due)}</span>{/if}
                    {/if}
                    {#if count.total}
                      <span class="count"><progress max={count.total} value={count.done} aria-label={t("Progress")}></progress>{t("{0} of {1}", [count.done, count.total])}</span>
                    {/if}
                  </span>
                {/if}
              </button>
            </li>
          {/each}
        </ol>
      </section>
    {:else}
      <Empty icon="star" text={t("A milestone is a date to reach, with the pages and tasks that lead to it.")}/>
    {/each}
  </div>
</div>

<style>
  .top { justify-content: space-between; margin-bottom: 32px; }
  .top h1 { margin: 0; }
  /* Month on the left step, its milestones one step right, on one line through all months. */
  section { display: grid; grid-template-columns: 128px minmax(0, 1fr); column-gap: 8px; }
  h2 { margin: 0; padding-top: 14px; font-size: 13px; font-weight: 650; line-height: 1.5; color: var(--text); }
  h2::first-letter { text-transform: uppercase; }
  ol { display: grid; gap: 10px; margin: 0; padding: 0 0 28px 24px; list-style: none; border-inline-start: 2px solid var(--line-strong); }
  li { position: relative; }
  li::before { content: ""; position: absolute; top: 19px; inset-inline-start: -30px; width: 10px; height: 10px; border-radius: 50%; background: var(--kind-milestone); box-shadow: 0 0 0 4px var(--bg); }
  li.done::before { background: var(--atlas); }
  li > button { display: grid; gap: 8px; width: 100%; padding: 14px 16px; text-align: start; font-size: 14px; }
  .line { display: flex; align-items: center; gap: 10px; min-width: 0; }
  .name { flex: 1; min-width: 0; font-size: 15px; font-weight: 600; color: var(--text); overflow-wrap: anywhere; }
  .facts { flex-wrap: wrap; gap: 4px 12px; padding-inline-start: 28px; font-size: 12.5px; color: var(--muted); }
  .distance { color: var(--text-2); }
  .distance.late { color: var(--warning); }
  .count { display: flex; align-items: center; gap: 8px; margin-inline-start: auto; font-variant-numeric: tabular-nums; }
  .count progress { flex: none; width: 96px; }
  @media (width < 720px) {
    section { grid-template-columns: minmax(0, 1fr); }
    h2 { padding: 0 0 10px; }
    ol { margin-inline-start: 4px; padding-inline-start: 20px; }
    li::before { inset-inline-start: -26px; }
  }
</style>
