<script lang="ts">
  import {
    defaultWebSearchConfig,
    type WebSearchConfig,
    type WebSearchDepth,
    type WebSearchFallback,
    type WebSearchProviderConfig,
    type WebSearchProviderId,
    type WebSearchProviderMeta,
    type WebSearchSafeSearch,
  } from "../../../../shared/web-search";
  import { t } from "../../lib/i18n.svelte";
  import { settings } from "../../lib/settings.svelte";
  import { ensureWebSearchConfig } from "../../lib/settings/web-search";
  import Select from "../controls/Select.svelte";
  import Icon from "../Icon.svelte";
  import SettingsRow from "./SettingsRow.svelte";

  interface Props {
    id: WebSearchProviderId;
    meta: WebSearchProviderMeta;
    entry: WebSearchProviderConfig;
    mutate: (fn: (target: WebSearchProviderConfig) => void) => void;
  }

  let { id, meta, entry, mutate }: Props = $props();

  const ws = $derived<WebSearchConfig>(settings.settings?.webSearch ?? defaultWebSearchConfig());
  const opts = $derived(meta.options);
  const maxCap = $derived(opts.maxResults?.max ?? 20);
  const answerOnly = $derived(
    (id === "perplexity" && entry.mode === "sonar") || (id === "kagi" && entry.mode === "fastgpt"),
  );
  const effectiveResults = $derived(Math.min(maxCap, Math.max(1, entry.maxResults ?? ws.maxResults)));
  const defaultResults = $derived(Math.min(maxCap, 8));
  const resultsFill = $derived(
    maxCap > 1 ? `${((effectiveResults - 1) / (maxCap - 1)) * 100}%` : "100%",
  );

  const timeoutSec = $derived(
    Math.min(60, Math.max(5, Math.round((entry.timeoutMs ?? ws.timeoutMs ?? 15_000) / 1000))),
  );
  const timeoutFill = $derived(`${((timeoutSec - 5) / 55) * 100}%`);

  const effectiveDepth = $derived<WebSearchDepth>(
    opts.depth?.includes(entry.depth ?? ws.depth) ? (entry.depth ?? ws.depth) : "balanced",
  );
  const effectiveSafe = $derived<WebSearchSafeSearch>(entry.safeSearch ?? ws.safeSearch);
  const effectiveFallback = $derived<WebSearchFallback>(
    id === "duckduckgo" && ws.fallback === "duckduckgo" ? "none" : ws.fallback,
  );

  function updateGlobal(fn: (config: WebSearchConfig) => void): void {
    if (!settings.settings) return;
    fn(ensureWebSearchConfig(settings.settings));
  }

  function depthLabel(value: WebSearchDepth): string {
    if (id === "tavily") {
      if (value === "fast") return t("Fast");
      if (value === "deep") return t("Advanced");
      return t("Basic");
    }
    if (value === "deep") return t("Deep");
    return t("Standard");
  }

  const CONTENT_COPY: Record<
    "markdown" | "text" | "excerpts" | "snippets",
    { title: string; desc: string }
  > = $derived({
    markdown: {
      title: t("Include page Markdown"),
      desc: t("Return page body excerpts formatted as Markdown alongside links."),
    },
    text: {
      title: t("Include page text"),
      desc: t("Request full extracted page text instead of short highlights."),
    },
    excerpts: {
      title: t("Longer excerpts"),
      desc: t("Increase maximum excerpt length per result for deeper reading."),
    },
    snippets: {
      title: t("Extra snippets"),
      desc: t("Request additional surrounding snippets from each page."),
    },
  });

  const FALLBACKS: Array<{ value: WebSearchFallback; label: string }> = $derived(
    id === "duckduckgo"
      ? [
          { value: "auto", label: t("Any ready") },
          { value: "none", label: t("Off") },
        ]
      : [
          { value: "duckduckgo", label: "DuckDuckGo" },
          { value: "auto", label: t("Any ready") },
          { value: "none", label: t("Off") },
        ],
  );
</script>

<div class="ws-panel">
  <div class="st-group">
    <h3 class="st-group-title">{t("Provider options")}</h3>
    <div class="st-card">
      {#if opts.mode === "exa"}
        <SettingsRow title={t("Search mode")} description={t("Retrieval strategy used by Exa for queries on this backend.")}>
          <div class="ws-segmented" role="group" aria-label={t("Search mode")}>
            {#each [["auto", t("Auto")], ["neural", "Neural"], ["fast", t("Fast")], ["deep", t("Deep")]] as [val, label] (val)}
              <button
                class="ws-seg-btn"
                class:is-on={(entry.mode ?? "auto") === val}
                type="button"
                onclick={() => { if ((entry.mode ?? "auto") !== val) mutate((target) => (target.mode = val)); }}
              >
                {label}
              </button>
            {/each}
          </div>
        </SettingsRow>
      {:else if opts.mode === "perplexity"}
        <SettingsRow title={t("Perplexity mode")} description={t("Search API returns ranked web links; Sonar AI synthesizes an answer.")}>
          <div class="ws-segmented" role="group" aria-label={t("Perplexity mode")}>
            {#each [["search", t("Search API")], ["sonar", t("Sonar AI")]] as [val, label] (val)}
              <button
                class="ws-seg-btn"
                class:is-on={(entry.mode ?? "search") === val}
                type="button"
                onclick={() => { if ((entry.mode ?? "search") !== val) mutate((target) => (target.mode = val)); }}
              >
                {label}
              </button>
            {/each}
          </div>
        </SettingsRow>
        {#if entry.mode === "sonar"}
          <SettingsRow title={t("Model")} description={t("Sonar model used when Sonar AI mode is selected.")}>
            <div style="width: 220px; max-width: 100%">
              <Select
                class="st-select"
                value={entry.model ?? "sonar"}
                options={[
                  { value: "sonar", label: "sonar" },
                  { value: "sonar-pro", label: "sonar-pro" },
                  { value: "sonar-reasoning-pro", label: "sonar-reasoning-pro" },
                ]}
                onchange={(v) => mutate((target) => (target.model = v ?? "sonar"))}
              />
            </div>
          </SettingsRow>
        {/if}
      {:else if opts.mode === "linkup"}
        <SettingsRow title={t("Output mode")} description={t("Choose between a cited answer or raw search source links.")}>
          <div class="ws-segmented" role="group" aria-label={t("Output mode")}>
            {#each [["sourcedAnswer", t("Sourced answer")], ["searchResults", t("Search results")]] as [val, label] (val)}
              <button
                class="ws-seg-btn"
                class:is-on={(entry.mode ?? "sourcedAnswer") === val}
                type="button"
                onclick={() => { if ((entry.mode ?? "sourcedAnswer") !== val) mutate((target) => (target.mode = val)); }}
              >
                {label}
              </button>
            {/each}
          </div>
        </SettingsRow>
      {:else if opts.mode === "parallel"}
        <SettingsRow title={t("Parallel mode")} description={t("One-shot runs a single fast pass; Agentic performs multi-step retrieval.")}>
          <div class="ws-segmented" role="group" aria-label={t("Parallel mode")}>
            {#each [["one-shot", t("One-shot")], ["agentic", t("Agentic")]] as [val, label] (val)}
              <button
                class="ws-seg-btn"
                class:is-on={(entry.mode ?? "one-shot") === val}
                type="button"
                onclick={() => { if ((entry.mode ?? "one-shot") !== val) mutate((target) => (target.mode = val)); }}
              >
                {label}
              </button>
            {/each}
          </div>
        </SettingsRow>
      {:else if opts.mode === "kagi"}
        <SettingsRow title={t("Kagi mode")} description={t("Web search returns ranked links; FastGPT returns a synthesized summary.")}>
          <div class="ws-segmented" role="group" aria-label={t("Kagi mode")}>
            {#each [["search", t("Web search")], ["fastgpt", "FastGPT"]] as [val, label] (val)}
              <button
                class="ws-seg-btn"
                class:is-on={(entry.mode ?? "search") === val}
                type="button"
                onclick={() => { if ((entry.mode ?? "search") !== val) mutate((target) => (target.mode = val)); }}
              >
                {label}
              </button>
            {/each}
          </div>
        </SettingsRow>
      {:else if opts.mode === "valyu"}
        <SettingsRow title={t("Source scope")} description={t("Restrict Valyu results to the open web, proprietary corpora, or both.")}>
          <div class="ws-segmented" role="group" aria-label={t("Source scope")}>
            {#each [["all", t("All")], ["web", t("Web")], ["proprietary", t("Proprietary")]] as [val, label] (val)}
              <button
                class="ws-seg-btn"
                class:is-on={(entry.mode ?? "all") === val}
                type="button"
                onclick={() => { if ((entry.mode ?? "all") !== val) mutate((target) => (target.mode = val)); }}
              >
                {label}
              </button>
            {/each}
          </div>
        </SettingsRow>
      {/if}

      {#if opts.engine === "serpapi"}
        <SettingsRow title={t("Search engine")} description={t("Upstream engine queried through SerpApi.")}>
          <div style="width: 200px; max-width: 100%">
            <Select
              class="st-select"
              value={entry.engine ?? "google"}
              options={[
                { value: "google", label: "Google" },
                { value: "bing", label: "Bing" },
                { value: "duckduckgo", label: "DuckDuckGo" },
                { value: "yandex", label: "Yandex" },
                { value: "baidu", label: "Baidu" },
              ]}
              onchange={(v) => mutate((target) => (target.engine = v ?? "google"))}
            />
          </div>
        </SettingsRow>
      {:else if opts.engine === "searxng"}
        <SettingsRow title={t("Engines")} description={t("Optional comma-separated engine names enabled on this SearXNG instance.")}>
          <input
            class="st-input"
            style="width: 240px; max-width: 100%"
            value={entry.engine ?? ""}
            placeholder="duckduckgo, google, brave"
            spellcheck="false"
            aria-label={t("Engines")}
            oninput={(e) => {
              const v = e.currentTarget.value.trim();
              mutate((target) => {
                if (v) target.engine = v;
                else delete target.engine;
              });
            }}
          />
        </SettingsRow>
      {/if}

      {#if opts.maxResults && !answerOnly}
        <div class="st-row scale-row">
          <div class="st-row-copy">
            <label for="ws-max-results" class="st-row-title">{t("Default results")}</label>
            <p class="st-row-desc">{t("Default number of results returned by {0} when the agent omits maxResults.", [meta.name])}</p>
          </div>
          <div class="scale-control">
            <input
              id="ws-max-results"
              type="range"
              min="1"
              max={maxCap}
              step="1"
              value={effectiveResults}
              style:--range-fill={resultsFill}
              oninput={(e) => {
                const val = e.currentTarget.valueAsNumber;
                mutate((target) => (target.maxResults = val));
              }}
            />
            <output for="ws-max-results">{effectiveResults}</output>
            <button
              class="st-btn st-btn--quiet"
              type="button"
              aria-label={t("Reset to {0}", [String(defaultResults)])}
              disabled={effectiveResults === defaultResults}
              onclick={() => mutate((target) => delete target.maxResults)}
            >
              <Icon name="refresh" size={14} />
            </button>
          </div>
        </div>
      {/if}

      {#if opts.depth}
        <SettingsRow title={t("Search depth")} description={t("Default depth when the agent does not override depth per query.")}>
          <div class="ws-segmented" role="group" aria-label={t("Search depth")}>
            {#each opts.depth as val (val)}
              <button
                class="ws-seg-btn"
                class:is-on={effectiveDepth === val}
                type="button"
                onclick={() => { if (effectiveDepth !== val) mutate((target) => (target.depth = val)); }}
              >
                {depthLabel(val)}
              </button>
            {/each}
          </div>
        </SettingsRow>
      {/if}

      {#if opts.safeSearch === "tri"}
        <SettingsRow title={t("Safe search")} description={t("Safe search filtering sent to {0}.", [meta.name])}>
          <div class="ws-segmented" role="group" aria-label={t("Safe search")}>
            {#each [["off", t("Off")], ["moderate", t("Moderate")], ["strict", t("Strict")]] as [val, label] (val)}
              <button
                class="ws-seg-btn"
                class:is-on={effectiveSafe === val}
                type="button"
                onclick={() => { if (effectiveSafe !== val) mutate((target) => (target.safeSearch = val as WebSearchSafeSearch)); }}
              >
                {label}
              </button>
            {/each}
          </div>
        </SettingsRow>
      {:else if opts.safeSearch === "binary"}
        {@const isOn = effectiveSafe !== "off"}
        <SettingsRow title={t("Safe search")} description={t("Safe search filtering sent to {0}.", [meta.name])}>
          <div class="ws-segmented" role="group" aria-label={t("Safe search")}>
            <button
              class="ws-seg-btn"
              class:is-on={!isOn}
              type="button"
              onclick={() => { if (isOn) mutate((target) => (target.safeSearch = "off")); }}
            >
              {t("Off")}
            </button>
            <button
              class="ws-seg-btn"
              class:is-on={isOn}
              type="button"
              onclick={() => { if (!isOn) mutate((target) => (target.safeSearch = "strict")); }}
            >
              {id === "mojeek" ? t("On") : t("Active")}
            </button>
          </div>
        </SettingsRow>
      {/if}

      {#if opts.includeAnswer}
        <label class="st-switch st-row">
          <span class="st-switch-copy">
            <strong>{opts.includeAnswer === "ai" ? t("Include AI answer") : t("Include answer box")}</strong>
            <span>
              {opts.includeAnswer === "ai"
                ? t("Include Tavily's synthesized answer alongside source links.")
                : t("Include featured answer boxes from search results when present.")}
            </span>
          </span>
          <input
            type="checkbox"
            checked={entry.includeAnswer ?? ws.includeAnswer}
            onchange={(e) => mutate((target) => (target.includeAnswer = e.currentTarget.checked))}
          />
          <span class="st-switch-track" aria-hidden="true"></span>
        </label>
      {/if}

      {#if opts.includeContent}
        {@const copy = CONTENT_COPY[opts.includeContent]}
        <label class="st-switch st-row">
          <span class="st-switch-copy">
            <strong>{copy.title}</strong>
            <span>{copy.desc}</span>
          </span>
          <input
            type="checkbox"
            checked={entry.includeContent ?? ws.includeContent}
            onchange={(e) => mutate((target) => (target.includeContent = e.currentTarget.checked))}
          />
          <span class="st-switch-track" aria-hidden="true"></span>
        </label>
      {/if}
    </div>
  </div>

  <div class="st-group">
    <h3 class="st-group-title">{t("Reliability")}</h3>
    <div class="st-card">
      <div class="st-row scale-row">
        <div class="st-row-copy">
          <label for="ws-timeout-sec" class="st-row-title">{t("Search timeout")}</label>
          <p class="st-row-desc">{t("Maximum wait per search request before fallback.")}</p>
        </div>
        <div class="scale-control">
          <input
            id="ws-timeout-sec"
            type="range"
            min="5"
            max="60"
            step="5"
            value={timeoutSec}
            style:--range-fill={timeoutFill}
            oninput={(e) => {
              const val = e.currentTarget.valueAsNumber * 1000;
              mutate((target) => (target.timeoutMs = val));
            }}
          />
          <output for="ws-timeout-sec">{timeoutSec} s</output>
          <button
            class="st-btn st-btn--quiet"
            type="button"
            aria-label={t("Reset to {0}", ["15 s"])}
            disabled={timeoutSec === 15}
            onclick={() => mutate((target) => delete target.timeoutMs)}
          >
            <Icon name="refresh" size={14} />
          </button>
        </div>
      </div>

      <SettingsRow title={t("Fallback")} description={t("Where to route search if the active provider fails or lacks credentials.")}>
        <div class="ws-segmented" role="group" aria-label={t("Fallback")}>
          {#each FALLBACKS as opt (opt.value)}
            <button
              class="ws-seg-btn"
              class:is-on={effectiveFallback === opt.value}
              type="button"
              onclick={() => { if (effectiveFallback !== opt.value) updateGlobal((c) => (c.fallback = opt.value)); }}
            >
              {opt.label}
            </button>
          {/each}
        </div>
      </SettingsRow>
    </div>
  </div>
</div>

<style>
  .scale-row {
    flex-wrap: wrap;
  }
  .scale-control {
    display: flex;
    align-items: center;
    gap: 8px;
    flex: 0 1 260px;
    width: 260px;
    max-width: 100%;
  }
  .scale-control input[type="range"] {
    min-width: 80px;
    width: 100%;
    height: var(--control-h);
    margin: 0;
    cursor: pointer;
  }
  .scale-control output {
    min-width: 5ch;
    color: var(--text-2);
    font-size: 12px;
    font-variant-numeric: tabular-nums;
    text-align: end;
    white-space: nowrap;
  }
  /* Its place is kept, so the slider does not jump while it is dragged off the default. */
  .scale-control button {
    order: -1;
    flex: none;
    width: var(--control-h);
    padding: 0;
  }
  .scale-control button:disabled { visibility: hidden; }
</style>
