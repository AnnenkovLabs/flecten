<script lang="ts">
  import { t } from "../../../lib/i18n.svelte";
  import { levelsOf, type ModelEntry } from "../../../lib/models/choice";
  import type { PickerGroup } from "../../../lib/models/picker-list";
  import { REASONING_LABELS } from "../../../lib/settings-utils";
  import { readFlexure, saveFlexure } from "../../../lib/themes/flexure/preferences";
  import { modelKey, scaleStops, type ScaleStop, stopAt, WORD_INSIDE } from "../../../lib/themes/flexure/scale";
  import { ScalePaint } from "../../../lib/themes/flexure/scale-paint";
  import type { ReasoningChoice } from "../../../lib/types";
  import Icon from "../../Icon.svelte";
  import ModelGlyph from "../../ModelGlyph.svelte";

  let { id, groups, cursor, searching, chosen, level, isFavorite, onToggleFavorite, onToggleProvider, onPick, element = $bindable() }: {
    id: string;
    groups: PickerGroup[];
    cursor: number;
    searching: boolean;
    /** The model the chat is on, or the one that waits for a yes. */
    chosen: { provider: string; model: string };
    level: ReasoningChoice;
    isFavorite: (provider: string, entry: ModelEntry) => boolean;
    onToggleFavorite: (provider: string, entry: ModelEntry) => void;
    onToggleProvider: (provider: string) => void;
    onPick: (provider: string, entry: ModelEntry, level: ReasoningChoice) => void;
    element?: HTMLDivElement | undefined;
  } = $props();

  interface Row { key: string; provider: string; entry: ModelEntry; stops: ScaleStop[]; toggle: boolean }

  const paint = new ScalePaint();
  let kept = $state(readFlexure().levels);
  /** A level that is only looked at: under the pointer, or set with the arrows. */
  let tried = $state<{ key: string; level: ReasoningChoice } | null>(null);
  let hover = $state<string | null>(null);

  const stops = $derived(scaleStops(groups));
  const rows = $derived<Row[]>(groups.filter((group) => group.expanded).flatMap(({ provider, entries }) =>
    entries.map((entry) => {
      const key = modelKey(provider.id, entry);
      return { key, provider: provider.id, entry, stops: stops.get(key) ?? [], toggle: levelsOf(provider.models, entry.id).toggle };
    })));

  const isChosen = (row: Row): boolean => row.provider === chosen.provider && row.entry.ids.includes(chosen.model);

  function stopOf(row: Row): ScaleStop | undefined {
    const wanted = tried?.key === row.key ? tried.level : isChosen(row) ? level : kept[row.key];
    return row.stops.find((stop) => stop.level === wanted) ?? row.stops[0];
  }

  function word(row: Row): string {
    const now = stopOf(row)?.level;
    if (!now || row.stops.length < 2) return "";
    if (row.toggle) return now === "none" ? t("Off") : t("On");
    return now === "auto" ? t("auto") : (REASONING_LABELS[now] ?? now);
  }

  $effect(() => {
    paint.show(rows.map((row, index) => ({
      key: row.key, stops: row.stops, at: stopOf(row)?.at ?? 0, chosen: isChosen(row),
      hot: hover === null ? index === cursor : hover === row.key,
    })));
  });

  function look(event: PointerEvent & { currentTarget: HTMLElement }, row: Row): void {
    const box = event.currentTarget.getBoundingClientRect();
    const stop = stopAt(row.stops, (event.clientX - box.left) / box.width);
    hover = row.key;
    tried = stop ? { key: row.key, level: stop.level } : null;
  }

  function pick(row: Row): void {
    const next = stopOf(row)?.level ?? "auto";
    kept = { ...kept, [row.key]: next };
    saveFlexure({ levels: kept });
    onPick(row.provider, row.entry, next);
  }

  /** Moves the level of the row under the keyboard. Returns whether the row has levels. */
  export function nudge(by: number): boolean {
    const row = rows[cursor];
    if (!row || row.stops.length < 2) return false;
    const from = row.stops.findIndex((stop) => stop === stopOf(row));
    const next = row.stops[Math.max(0, Math.min(row.stops.length - 1, from + by))];
    if (next) tried = { key: row.key, level: next.level };
    return true;
  }

  export function commit(): void {
    const row = rows[cursor];
    if (row) pick(row);
  }
</script>

<div class="scale" bind:this={element}>
  {#each groups as group (group.provider.id)}
    {#if groups.length > 1}
      <button class="scale-by" type="button" id={`${id}-provider-${group.provider.id}`} data-picker-focus disabled={searching}
        aria-expanded={group.expanded} aria-controls={`${id}-models-${group.provider.id}`} onclick={() => onToggleProvider(group.provider.id)}>
        {group.provider.name}{#if !group.expanded}<span>{group.entries.length}</span>{/if}
      </button>
    {/if}
    <div role="listbox" id={`${id}-models-${group.provider.id}`} aria-label={group.provider.name} hidden={!group.expanded}>
      {#each group.expanded ? group.entries : [] as entry (entry.family ?? entry.id)}
        {@const index = rows.findIndex((row) => row.key === modelKey(group.provider.id, entry))}
        {@const row = rows[index]}
        {#if row}
          {@const favorite = isFavorite(group.provider.id, entry)}
          <div class="scale-row" class:is-chosen={isChosen(row)} class:is-hot={hover === null ? index === cursor : hover === row.key}>
            <canvas aria-hidden="true" width="0" {@attach paint.row(row.key)}></canvas>
            {#if row.stops.length > 1}{@const at = stopOf(row)?.at ?? 1}
              <span class="marks" aria-hidden="true">{#each row.stops as stop (stop.level)}
                <i style:left={`calc(${stop.at * 100}% - 1px)`} class:is-here={stop.at === at}
                  class:is-under={stop.at < at || (at < WORD_INSIDE && stop.at < at + 0.14)}></i>{/each}</span>
            {/if}
            <button class="scale-pick" type="button" role="option" tabindex="-1" id={`${id}-row-${index}`} data-row-index={index}
              aria-selected={isChosen(row)} aria-label={[entry.name, word(row)].filter(Boolean).join(", ")}
              onpointermove={(event) => look(event, row)} onpointerleave={() => { hover = null; tried = null; }}
              onclick={() => pick(row)}>
              <b>{entry.name}</b><span class:is-out={(stopOf(row)?.at ?? 1) < WORD_INSIDE}>{word(row)}</span>
            </button>
            <button class="scale-mark" class:is-on={favorite} type="button" tabindex="-1" aria-pressed={favorite}
              aria-label={favorite ? t("Remove {0} from favorites", [entry.name]) : t("Add {0} to favorites", [entry.name])}
              onclick={() => onToggleFavorite(group.provider.id, entry)}>
              <span class="logo"><ModelGlyph modelId={entry.family ?? entry.id} model={entry.info} provider={group.provider} size={14} /></span>
              <span class="star"><Icon name="star" size={13} /></span>
            </button>
          </div>
        {/if}
      {/each}
    </div>
  {:else}
    <p class="empty">{t("No results")}</p>
  {/each}
</div>

<style>
  .scale {
    position: relative;
    flex: 1;
    min-height: 0;
    padding: 9px;
    overflow-y: auto;
    overscroll-behavior: contain;
    scrollbar-width: none;
    /* The list runs out softly on the side where there is more of it. */
    mask-image: linear-gradient(transparent, #000 var(--more-above), #000 calc(100% - var(--more-below)), transparent);
    /* Longhands: the minifier folds the shorthand and the timeline into a form browsers reject. */
    animation-name: more;
    animation-timing-function: linear;
    animation-fill-mode: both;
    animation-timeline: scroll(self);
  }

  @property --more-above { syntax: "<length>"; inherits: false; initial-value: 0px; }
  @property --more-below { syntax: "<length>"; inherits: false; initial-value: 0px; }

  @keyframes more {
    0% { --more-above: 0px; --more-below: 36px; }
    12% { --more-above: 36px; }
    88% { --more-below: 36px; }
    100% { --more-above: 36px; --more-below: 0px; }
  }

  canvas {
    position: absolute;
    top: 0;
    left: 0;
    width: calc(100% + 9px);
    height: 100%;
    fill: var(--raised-hover);
    stroke: var(--groove);
    pointer-events: none;
  }

  /* As many marks as the model has levels; the one it stands on is taller. */
  .marks i {
    position: absolute;
    top: 19px;
    width: 1px;
    height: 6px;
    background: var(--text);
    opacity: 0.18;
    pointer-events: none;
  }

  .marks .is-here {
    top: 15px;
    height: 14px;
    opacity: 0.5;
  }

  :is(.is-chosen, .is-hot) .marks i {
    opacity: 0.35;
  }

  /* The sheet, its end and the word of the level lie here. */
  :is(.is-chosen, .is-hot) .marks :is(.is-under, .is-here, :last-child) {
    opacity: 0;
  }

  .scale-by {
    position: relative;
    display: flex;
    gap: 8px;
    padding: 12px 10px 5px;
    color: var(--muted);
    font-size: 12.5px;
    font-weight: 500;
  }

  .scale-by:hover:not(:disabled) {
    color: var(--text);
  }

  .scale-row {
    position: relative;
    height: 44px;
    margin-bottom: 2px;
    color: var(--text-body);
  }

  .scale-pick {
    position: absolute;
    inset: 0;
    border-radius: 16px;
    color: inherit;
    font-size: 14.5px;
    text-align: left;
  }

  .scale-pick b,
  .scale-pick span {
    position: absolute;
    top: 0;
    line-height: 44px;
    white-space: nowrap;
  }

  .scale-pick b {
    left: 46px;
    max-width: calc(52% - 58px);
    overflow: hidden;
    font-weight: 500;
    text-overflow: ellipsis;
  }

  .scale-pick span {
    right: calc(100% - var(--to) + 13px);
    color: var(--muted);
    font-size: 13px;
    font-weight: 500;
    opacity: 0;
    transition: opacity 120ms;
  }

  /* On a short sheet the word would run into the name, so it stands in the groove behind it. */
  .scale-pick .is-out {
    right: auto;
    left: calc(var(--to) + 13px);
  }

  .is-hot,
  :is(.is-hot, .is-chosen) .scale-pick span {
    color: var(--text);
  }

  .is-chosen .scale-pick b,
  .is-chosen .scale-pick span:not(.is-out) {
    color: #fff;
    font-weight: 600;
    text-shadow: 0 1px 3px rgba(10, 6, 20, 0.55);
  }

  :is(.is-chosen, .is-hot) .scale-pick span {
    opacity: 1;
  }

  .scale-mark {
    position: absolute;
    top: 9px;
    left: 10px;
    display: grid;
    place-items: center;
    width: 26px;
    height: 26px;
    border-radius: 9px;
    background: var(--logo-tile);
    box-shadow: inset 1px 1px 0 rgba(255, 255, 255, 0.08), 1px 2px 3px rgb(3 3 5 / 0.45);
    color: var(--text);
  }

  .is-chosen .scale-mark {
    background: rgba(12, 9, 20, 0.62);
    color: #fff;
  }

  .scale-mark > span {
    display: grid;
    grid-area: 1 / 1;
    transition: opacity 120ms, scale 200ms var(--ease-soft);
  }

  .star {
    opacity: 0;
    scale: 0.6;
  }

  .scale-mark:hover .logo {
    opacity: 0;
  }

  .scale-mark:hover .star {
    opacity: 1;
    scale: 1;
  }

  .scale-mark.is-on::after {
    content: "";
    position: absolute;
    right: -2px;
    bottom: -2px;
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--need);
  }

  .scale-mark.is-on .star {
    color: var(--need);
  }

  .empty {
    position: relative;
    padding: 16px;
    color: var(--muted);
    font-size: 13px;
    text-align: center;
  }
</style>
