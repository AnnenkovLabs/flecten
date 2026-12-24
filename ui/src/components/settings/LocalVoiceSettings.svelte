<script lang="ts">
  import { formatBytes } from "../../lib/composer/queue";
  import { countLabel, formatNumber } from "../../lib/format";
  import { i18n, t } from "../../lib/i18n.svelte";
  import type { VoiceModel } from "../../lib/voice-settings";
  import { cancelVoice, checkVoice, prepareVoice, voiceSetup } from "../../lib/voice-setup.svelte";
  import Icon from "../Icon.svelte";

  let { language, chosen, onchoose }: {
    language: string;
    chosen: string | undefined;
    onchoose: (model: string) => void;
  } = $props();

  const speeds = { fast: 0, slow: 1, "no-memory": 2 };
  const setup = $derived(voiceSetup.setup);
  const download = $derived(setup?.download);
  // Which download runs: a model id, "" for the engine, null for none.
  const busy = $derived(voiceSetup.job?.model ?? (download ? (download.model ?? "") : null));
  const models = $derived([...(setup?.models ?? [])].sort((a, b) =>
    Number(b.id === setup?.recommended) - Number(a.id === setup?.recommended) ||
    a.missing.length - b.missing.length ||
    speeds[a.speed] - speeds[b.speed] ||
    (a.error ?? Infinity) - (b.error ?? Infinity)));

  // Also asks again when a download starts or ends.
  $effect(() => {
    void voiceSetup.job;
    void checkVoice(language);
  });
  $effect(() => {
    if (busy === null) return;
    const timer = setInterval(() => void checkVoice(language), 1000);
    return () => clearInterval(timer);
  });

  function facts(model: VoiceModel): string {
    return [
      formatBytes(model.bytes),
      model.error === undefined ? "" : t("{0}% errors in your languages", [formatNumber(model.error)]),
      countLabel(model.languages.length, "language"),
    ].filter(Boolean).join(" · ");
  }

  function warning(model: VoiceModel): string {
    const names = new Intl.DisplayNames([i18n.locale], { type: "language" });
    const list = new Intl.ListFormat(i18n.locale, { type: "conjunction", style: "narrow" });
    return [
      model.missing.length
        ? t("Doesn't know: {0}", [list.format(model.missing.map((code) => names.of(code) ?? code))])
        : "",
      model.speed === "slow" ? t("Slow on this computer") : "",
      model.speed === "no-memory" ? t("Not enough memory") : "",
    ].filter(Boolean).join(" · ");
  }

  function get(model: string): void {
    onchoose(model);
    void prepareVoice(language, model);
  }
</script>

{#snippet progress(expected: number, preparing: string)}
  {@const received = download?.received ?? 0}
  {@const total = download?.total || expected}
  {@const received_all = download ? received >= total : voiceSetup.job?.seen}
  <div class="voice-progress">
    <progress aria-label={t("Progress")} max={total || 1} value={received_all ? total || 1 : received}></progress>
    {#if received_all}
      <span role="status">{preparing}</span>
    {:else if total}
      <span>{t("{0} of {1}", [formatBytes(received), formatBytes(total)])}</span>
    {/if}
  </div>
{/snippet}

{#snippet outcome(model: string)}
  {#if voiceSetup.paused === model && busy === null}
    <p class="voice-note" role="status">{t("Download paused. It continues from the same place.")}</p>
  {/if}
  {#if voiceSetup.failure?.model === model}
    <p class="st-error voice-note" role="status">{voiceSetup.failure.message}</p>
  {/if}
{/snippet}

{#if voiceSetup.checkFailure}
  <p class="st-hint st-error voice-line" role="status">{voiceSetup.checkFailure}</p>
{/if}

{#if !setup}
  {#if !voiceSetup.checkFailure}<p class="st-hint voice-line" role="status">{t("Checking this computer…")}</p>{/if}
{:else if !setup.engine}
  <div class="st-row st-row--stacked">
    <p class="voice-intro">{t("Flecten will check this computer and recommend a model. The recognition engine takes about 23 MB.")}</p>
    {#if busy !== null}{@render progress(0, t("Installing the engine…"))}{/if}
    {#if busy === null || voiceSetup.job}
      <button type="button" class="st-btn voice-start" class:st-btn--primary={busy === null} class:st-btn--quiet={busy !== null}
        onclick={() => (busy === null ? void prepareVoice(language) : cancelVoice())}>
        {busy === null ? t("Pick a model") : t("Cancel")}
      </button>
    {/if}
    {@render outcome("")}
  </div>
{:else}
  {#if setup.device}<p class="st-hint voice-line voice-device">{setup.device}</p>{/if}
  <div role="radiogroup" aria-label={t("Speech recognition model")}>
    {#each models as model (model.id)}
      {@const best = model.id === setup.recommended}
      {@const loading = busy === model.id}
      {@const note = warning(model)}
      <div class="st-row voice-model" data-model={model.id}>
        <label class="voice-pick">
          <input type="radio" name="voice-model" value={model.id} checked={chosen === model.id}
            disabled={!model.installed && model.speed === "no-memory"} onchange={() => onchoose(model.id)} />
          <span class="st-row-copy">
            <span class="voice-name">
              <span class="st-row-title">{model.name}</span>
              {#if best}<span class="st-badge">{t("Recommended model")}</span>{/if}
            </span>
            <span class="st-row-desc">{facts(model)}</span>
            {#if note}<span class="st-row-desc voice-warning">{note}</span>{/if}
          </span>
        </label>
        {#if model.installed && !loading}
          <span class="voice-done"><Icon name="check" size={14} />{t("Downloaded")}</span>
        {:else if loading ? voiceSetup.job : model.speed !== "no-memory"}
          <button type="button" class="st-btn" class:st-btn--primary={best && !loading} class:st-btn--quiet={!best || loading}
            disabled={!loading && busy !== null} aria-label={loading ? undefined : t("Download {0}", [model.name])}
            onclick={() => (loading ? cancelVoice() : get(model.id))}>
            {loading ? t("Cancel") : t("Download")}
          </button>
        {/if}
        {#if loading}{@render progress(model.bytes, t("Preparing the model…"))}{/if}
        {@render outcome(model.id)}
      </div>
    {/each}
  </div>
  {#if models.some((model) => model.error !== undefined)}
    <p class="st-hint voice-line">{t("Errors: share of wrong words on the public FLEURS recordings.")}</p>
  {/if}
{/if}

<style>
  .voice-line { padding: 8px 12px; overflow-wrap: anywhere; }
  .voice-device { color: var(--text-2); }
  .voice-intro { color: var(--text-2); font-size: 13px; line-height: 1.5; text-wrap: pretty; }
  .voice-start { align-self: flex-start; }
  .voice-model { flex-wrap: wrap; row-gap: 8px; }
  .voice-model + .voice-model { border-top: 1px solid var(--line); }
  .voice-pick { display: flex; flex: 1; align-items: flex-start; gap: 10px; min-width: 0; cursor: pointer; }
  .voice-pick:has(input:disabled) { cursor: default; }
  .voice-pick input { appearance: none; width: 16px; height: 16px; flex: none; margin: 2px 0 0; border: 1px solid var(--muted); border-radius: 50%; }
  .voice-pick input:checked { border: 5px solid var(--primary); }
  .voice-pick input:disabled { opacity: 0.45; }
  .voice-name { display: flex; flex-wrap: wrap; align-items: center; gap: 4px 8px; }
  .voice-warning { color: var(--text-2); }
  .voice-done { display: inline-flex; align-items: center; gap: 6px; color: var(--muted); font-size: 12px; white-space: nowrap; }
  .voice-progress { display: flex; flex-basis: 100%; align-items: center; gap: 12px; color: var(--muted); font-size: 12px; font-variant-numeric: tabular-nums; }
  .voice-progress progress { flex: 1; min-width: 0; height: 4px; }
  .voice-note { flex-basis: 100%; color: var(--muted); font-size: 12px; line-height: 1.5; overflow-wrap: anywhere; }
  .voice-note.st-error { color: var(--error); }
</style>
