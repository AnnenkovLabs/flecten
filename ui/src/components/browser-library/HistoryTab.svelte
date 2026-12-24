<script lang="ts">
  import { onMount } from "svelte";
  import { SvelteSet } from "svelte/reactivity";
  import type { Visit } from "../../../../shared/browser-library";
  import { ask, library } from "../../lib/browser-library/api";
  import { type ClearPeriod, clearSince, dayKind, groupByDay } from "../../lib/browser-library/history";
  import { Load, problemText } from "../../lib/browser-library/load.svelte";
  import { formatNumber } from "../../lib/format";
  import { i18n, t } from "../../lib/i18n.svelte";
  import Select from "../controls/Select.svelte";
  import SettingsSearch from "../settings/SettingsSearch.svelte";
  import Confirm from "./Confirm.svelte";
  import HistoryKeep from "./HistoryKeep.svelte";
  import HistoryRow from "./HistoryRow.svelte";
  import ListState from "./ListState.svelte";

  const PAGE = 200;
  let find = $state("");
  /** Older visits are read a page at a time and added below. */
  let older = $state.raw<Visit[]>([]);
  let more = $state(false);
  let clearing = $state<ClearPeriod>();
  let error = $state("");
  const chosen = new SvelteSet<string>();

  async function page(before?: number): Promise<Visit[]> {
    const wanted = find.trim();
    const visits = await ask("visits", {
      action: "history.list",
      limit: PAGE,
      ...(wanted ? { find: wanted } : {}),
      ...(before === undefined ? {} : { before }),
    });
    more = visits.length === PAGE;
    return visits;
  }

  const newest = new Load(() => page());
  const visits = $derived([...(newest.value ?? []), ...older]);
  const days = $derived(groupByDay(visits));

  function reload(): void {
    older = [];
    chosen.clear();
    void newest.load();
  }

  async function earlier(): Promise<void> {
    error = "";
    try {
      const next = await page(visits.at(-1)?.at);
      older = [...older, ...next];
    } catch (problem) {
      error = problemText(problem);
    }
  }

  async function remove(ids: string[]): Promise<void> {
    if (await newest.change(() => library({ action: "history.delete", ids }))) {
      older = older.filter((visit) => !ids.includes(visit.id));
      for (const id of ids) chosen.delete(id);
    }
  }

  async function clear(period: ClearPeriod): Promise<void> {
    clearing = undefined;
    older = [];
    chosen.clear();
    await newest.change(() => library({ action: "history.clear", since: clearSince(period, Date.now()) }));
  }

  const periods = $derived<{ value: ClearPeriod | ""; label: string }[]>([
    { value: "", label: t("Clear…") },
    { value: "hour", label: t("Last hour") },
    { value: "today", label: t("Today") },
    { value: "week", label: t("Last 7 days") },
    { value: "month", label: t("Last 4 weeks") },
    { value: "all", label: t("All time") },
  ]);
  let period = $state<ClearPeriod | "">("");

  function dayName(day: number): string {
    const kind = dayKind(day, Date.now());
    if (kind === "today") return t("Today");
    if (kind === "yesterday") return t("Yesterday");
    return new Date(day).toLocaleDateString(i18n.locale, { weekday: "long", day: "numeric", month: "long", year: "numeric" });
  }

  let timer: ReturnType<typeof setTimeout> | undefined;
  function search(): void {
    clearTimeout(timer);
    timer = setTimeout(reload, 250);
  }

  $effect(() => {
    void find;
    search();
  });

  // The effect above reads the first page; leaving the tab drops a search still waiting.
  onMount(() => () => clearTimeout(timer));
</script>

<div class="bl-stack">
  <div class="bl-toolbar">
    <SettingsSearch class="bl-grow" bind:value={find} label={t("Search history")} />
    <Select class="st-input bl-clear" aria-label={t("Clear history")} bind:value={period} options={periods} onchange={(value) => { if (value) clearing = value; period = ""; }} />
  </div>
  <HistoryKeep />

  {#if clearing}
    {@const wanted = clearing}
    <Confirm question={t("Clear history: {0}? This cannot be undone.", [periods.find((entry) => entry.value === wanted)?.label])} action={t("Clear now")} onConfirm={() => void clear(wanted)} onCancel={() => (clearing = undefined)} />
  {/if}

  {#if chosen.size}
    <div class="bl-line">
      <span class="st-hint" role="status">{t("Selected: {0}", [formatNumber(chosen.size)])}</span>
      <button class="st-btn st-btn--danger st-btn--sm" type="button" disabled={newest.busy} onclick={() => void remove([...chosen])}>{t("Delete")}</button>
      <button class="st-btn st-btn--quiet st-btn--sm" type="button" onclick={() => chosen.clear()}>{t("Cancel")}</button>
    </div>
  {/if}

  <ListState
    loaded={newest.value !== undefined}
    error={newest.error || error}
    empty={!visits.length}
    emptyText={find.trim() ? t("No visit matches.") : t("No history yet.")}
    onRetry={reload}
  >
    {#each days as group (group.day)}
      <div class="st-group">
        <h3 class="st-group-title">{dayName(group.day)}</h3>
        <ul class="bl-frame bl-items">
          {#each group.visits as visit (visit.id)}
            <HistoryRow {visit} checked={chosen.has(visit.id)} onCheck={(on) => (on ? chosen.add(visit.id) : chosen.delete(visit.id))} onDelete={() => void remove([visit.id])} />
          {/each}
        </ul>
      </div>
    {/each}
    {#if more}
      <button class="st-btn st-btn--quiet bl-start" type="button" onclick={() => void earlier()}>{t("Show older")}</button>
    {/if}
  </ListState>
</div>
