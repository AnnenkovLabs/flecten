<script lang="ts">
  import { tick } from "svelte";
  import { countLabel } from "../../lib/format";
  import { t } from "../../lib/i18n.svelte";
  import { presetLabel, stationLabel } from "../../lib/review/labels";
  import { changeStations, railSpan } from "../../lib/review/setup";
  import type { ReviewStore } from "../../lib/review/store.svelte";
  import Icon from "../Icon.svelte";

  interface Props {
    review: ReviewStore;
  }

  let { review }: Props = $props();

  const form = $derived(review.form);
  /** Only what can run here, from the oldest starting point on the left to now on the right. */
  const stations = $derived(changeStations(review.overview?.presets ?? []));
  const active = $derived(stations.findIndex((station) => station.kind === form.choice));
  const span = $derived(
    railSpan(
      stations.map((station) => station.kind),
      active,
    ),
  );
  const current = $derived(stations[active]);

  let rail = $state<HTMLDivElement | null>(null);
  let field = $state<HTMLInputElement | null>(null);
  let typing = $state(false);
  const rangeShown = $derived(typing || form.choice === "range" || stations.length === 0);

  async function step(event: KeyboardEvent): Promise<void> {
    if (event.key !== "ArrowLeft" && event.key !== "ArrowRight") return;
    event.preventDefault();
    const from = active < 0 ? stations.length - 1 : active;
    const delta = event.key === "ArrowRight" ? 1 : -1;
    const next = stations[Math.max(0, Math.min(stations.length - 1, from + delta))];
    if (!next) return;
    form.choose(next.kind);
    await tick();
    rail?.querySelector<HTMLButtonElement>('[aria-checked="true"]')?.focus();
  }

  async function revealRange(): Promise<void> {
    typing = true;
    await tick();
    field?.focus();
  }
</script>

{#if stations.length > 0}
  <div class="review-rail-well">
    <div
      bind:this={rail}
      class="review-rail"
      role="radiogroup"
      aria-label={t("Recent changes")}
      style={`--stops: ${stations.length}; --from: ${span?.from ?? 0}; --to: ${span?.to ?? 0}`}
    >
      <span class="review-rail-line" aria-hidden="true"></span>
      {#if span}
        <span class="review-rail-fill" aria-hidden="true"></span>
      {/if}
      {#each stations as station, index (station.kind)}
        {@const on = index === active}
        {@const focusable = on || (active < 0 && index === stations.length - 1)}
        <button
          type="button"
          class="review-rail-stop"
          class:is-active={on}
          class:is-covered={span !== null && index > span.from && index <= span.to}
          role="radio"
          aria-checked={on}
          tabindex={focusable ? 0 : -1}
          data-tooltip={presetLabel(station.kind)}
          onclick={() => form.choose(station.kind)}
          onkeydown={(event) => void step(event)}
        >
          <span class="review-rail-node" aria-hidden="true">
            <span class="review-rail-dot"></span>
          </span>
          <span class="review-rail-name">{stationLabel(station.kind, station.detail)}</span>
        </button>
      {/each}
    </div>
    {#if current}
      <div class="review-rail-caption">
        <span class="review-rail-what">{presetLabel(current.kind)}</span>
        <span class="review-rail-size">
          {countLabel(current.files, "file")}
          <span class="review-add">+{current.additions}</span>
          <span class="review-del">-{current.deletions}</span>
        </span>
        {#if current.detail && current.kind !== "since-release"}
          <span class="review-rail-detail">{current.detail}</span>
        {/if}
      </div>
    {/if}
  </div>
{:else}
  <p class="st-hint">{t("No changes to review")}</p>
{/if}

{#if rangeShown}
  <input
    bind:this={field}
    class="st-input review-range"
    type="text"
    spellcheck="false"
    autocomplete="off"
    placeholder="HEAD~3..HEAD"
    aria-label={t("Commit or range")}
    value={form.rangeText}
    onfocus={(event) => form.typeRange(event.currentTarget.value)}
    oninput={(event) => form.typeRange(event.currentTarget.value)}
  />
{:else}
  <button type="button" class="review-more" onclick={() => void revealRange()}>
    <Icon name="branch" size={12} />
    {t("Commit or range")}
  </button>
{/if}
