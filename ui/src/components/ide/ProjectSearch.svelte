<script lang="ts">
  import { t } from "../../lib/i18n.svelte";
  import { splitPath } from "../../lib/file-text";
  import { fileIcon } from "../../lib/ide/editor";
  import { highlightSnippet } from "../../lib/ide/quick-search";
  import type { IdeSearch, SearchMatch } from "../../lib/ide/search.svelte";
  import ReplacePreview from "./ReplacePreview.svelte";
  import Icon from "../Icon.svelte";
  let { search, onOpen, onReplace }: { search: IdeSearch; onOpen: (match: SearchMatch) => void; onReplace: () => Promise<void> } = $props();
  let field: HTMLInputElement;
  let submitted = $state<Pick<IdeSearch, "query" | "include" | "caseSensitive" | "wholeWord"> | null>(null);
  const current = $derived(submitted?.query === search.query && submitted.include === search.include
    && submitted.caseSensitive === search.caseSensitive && submitted.wholeWord === search.wholeWord);
  const result = $derived(current && !search.busy && !search.error ? search.result : null);

  function find(): void {
    const { query, include, caseSensitive, wholeWord } = search;
    submitted = { query, include, caseSensitive, wholeWord };
    void search.find();
  }

  function clear(): void {
    search.query = "";
    find();
    field.focus();
  }

  const groups = $derived.by(() => {
    const map = new Map<string, SearchMatch[]>();
    for (const match of result?.matches ?? []) { const list = map.get(match.path) ?? []; list.push(match); map.set(match.path, list); }
    return [...map];
  });
</script>
<aside class="project-search" aria-label={t("Search project")}>
  <header>
    <strong>{t("Search")}</strong>
    <div>
      {#if search.query}<button type="button" data-tooltip={t("Clear search")} aria-label={t("Clear search")} onclick={clear}><Icon name="x" size={15} /></button>{/if}
      <button type="button" disabled={!search.query || search.busy} data-tooltip={t("Search again")} aria-label={t("Search again")} onclick={find}><Icon name="refresh" size={15} /></button>
    </div>
  </header>
  <form onsubmit={(event) => { event.preventDefault(); find(); }}>
    <label for="project-query">{t("Find in files")}</label>
    <div class="search-input">
      <input bind:this={field} id="project-query" placeholder={t("Search text")} bind:value={search.query} />
      <button type="button" aria-label={t("Match case")} aria-pressed={search.caseSensitive} data-tooltip={t("Match case")} onclick={() => search.caseSensitive = !search.caseSensitive}>Aa</button>
      <button type="button" aria-label={t("Whole word")} aria-pressed={search.wholeWord} data-tooltip={t("Whole word")} onclick={() => search.wholeWord = !search.wholeWord}>ab</button>
    </div>
    <label for="project-include">{t("Partial path")} <span>{t("optional")}</span></label>
    <input id="project-include" placeholder={t("src/ or .svelte")} bind:value={search.include} />
    <button class="search-submit" type="submit" disabled={search.busy || !search.query}><Icon name="search" size={14} />{search.busy ? t("Searching…") : t("Find")}<kbd>Enter</kbd></button>
  </form>
  <details class="replace-options"><summary>{t("Replace in project")}</summary><label for="project-replacement">{t("Replace with")}</label><input id="project-replacement" bind:value={search.replacement} placeholder="{t("New text")}" /><button type="button" disabled={search.busy || !search.query} onclick={() => void search.previewReplace()}>{t("Replacement preview")}</button></details>
  <div class="search-summary" role="status">
    {#if search.busy && !search.plan}{t("Searching…")}
    {:else if result?.matches.length}{t("Matches: {0}. Files: {1}", [result.matches.length, groups.length])}
    {:else if result}{t("No matches. Change the search text or remove the path filter.")}{/if}
  </div>
  <div class="search-results" aria-busy={search.busy}>
    {#if search.error && !search.plan}<p role="alert">{search.error}</p>{/if}
    {#if result?.limited}<p>{t("Only some results are shown. Refine the search text or partial path.")}</p>{/if}
    {#each groups as [path, matches] (path)}
      {@const parts = splitPath(path)}
      <details open>
        <summary data-tooltip={path}>
          <span style:color={fileIcon(path).color} class="result-icon"><Icon name="file" size={14} /></span>
          <span class="result-file">{parts.name}</span>
          {#if parts.dir}<span class="result-dir">{parts.dir}</span>{/if}
          <small>{matches.length}</small>
        </summary>
        {#each matches as match, index (index)}
          {@const snippet = highlightSnippet(match.text, search.query)}
          <button type="button" data-private data-tooltip={`${path}:${match.line}:${match.column}\n${match.text}`} onclick={() => onOpen(match)}><span class="line-number">{match.line}</span><span class="match-text">{snippet.before}{#if snippet.match}<mark>{snippet.match}</mark>{/if}{snippet.after}</span></button>
        {/each}
      </details>
    {/each}
  </div>
</aside>
{#if search.plan}<ReplacePreview {search} onApply={onReplace} />{/if}
<style>
  .replace-options { padding: 0 12px 8px; } .replace-options summary { padding: 4px 0; } .replace-options label { display: block; margin-block: 6px; } .replace-options > button { min-height: 30px; padding-inline: 8px; margin-top: 8px; border-radius: 4px; background: var(--raised); color: var(--text-2); font-size: 12px; }
  .project-search { overflow-y: auto; display: flex; flex-direction: column; min-height: 0; min-width: 0; background: var(--sidebar); font-size: 13px; }
  header { display: flex; align-items: center; justify-content: space-between; height: 36px; padding-inline: 12px 8px; flex: none; } header strong { font-weight: 600; } header button { width: 28px; height: 28px; border-radius: calc(5px * var(--round)); }
  header div { display: flex; align-items: center; gap: 2px; }
  button:disabled { opacity: .48; }
  header button:hover:enabled, .search-input button:hover:enabled { background: var(--raised); color: var(--text); }
  .search-input:focus-within, input:focus { border-color: var(--primary); }
  .search-input input:focus { outline: none; }
  .search-submit:hover:enabled, .replace-options > button:hover:enabled { background: var(--raised-hover); color: var(--text); }
  form { display: flex; flex-direction: column; gap: 6px; padding: 8px 12px 12px; } label { color: var(--text-2); font-size: 12px; } label span { color: var(--muted); } input { min-width: 0; width: 100%; background: var(--bg); border: 1px solid var(--line-strong); border-radius: 4px; padding: 6px 8px; height: 32px; font-size: 13px; }
  .search-input { display: flex; align-items: center; border: 1px solid var(--line-strong); border-radius: 4px; background: var(--bg); } .search-input input { border: 0; flex: 1; width: 0; } .search-input button { flex: none; width: 28px; height: 28px; font-size: 12px; color: var(--muted); } .search-input button[aria-pressed="true"] { background: var(--raised-hover); color: var(--text); box-shadow: inset 0 -2px var(--primary); }
  .search-submit { display: flex; align-items: center; gap: 8px; min-height: 30px; margin-top: 4px; padding-inline: 8px; background: var(--raised); border-radius: 4px; color: var(--text-2); } kbd { margin-inline-start: auto; color: var(--muted); font-size: 11px; } .search-summary { padding: 4px 12px 12px; font-size: 12px; color: var(--muted); }
  .search-results { overflow: auto; min-height: 88px; flex: 1; } summary { display: flex; align-items: center; gap: 6px; min-height: 30px; padding-inline: 12px; cursor: pointer; color: var(--text-2); } summary span { min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; } small { margin-inline-start: auto; color: var(--muted); font-size: 12px; font-variant-numeric: tabular-nums; }
  .result-icon { display: flex; flex: none; }
  .result-file { color: var(--text); }
  .result-dir { max-width: 40%; color: var(--muted); font-size: 12px; }
  .search-results [role="alert"] { color: var(--error); }
  .search-summary { font-variant-numeric: tabular-nums; }
  .search-summary:empty { display: none; }
  .search-results button { display: flex; width: 100%; min-height: 28px; gap: 8px; align-items: center; padding: 4px 10px 4px 16px; font-family: var(--mono); font-size: 12px; text-align: start; color: var(--text-2); } .search-results button:hover, summary:hover { background: var(--surface); } .line-number { color: var(--muted); flex: none; font-variant-numeric: tabular-nums; } .match-text { overflow: hidden; white-space: nowrap; text-overflow: ellipsis; } .match-text mark { background: color-mix(in srgb, var(--primary) 30%, transparent); color: var(--text); border-radius: 2px; } p { padding: 8px 12px; font-size: 12px; color: var(--muted); overflow-wrap: anywhere; }
  @media (max-height: 540px) {
    .search-results { flex: none; min-height: 0; overflow: visible; }
  }
  @media (prefers-reduced-motion: no-preference) {
    .search-input, input { transition: border-color var(--t-touch) var(--ease); }
    .search-submit, .search-input button, .search-results button, summary { transition: background-color var(--t-touch) var(--ease), color var(--t-touch) var(--ease); }
  }
</style>
