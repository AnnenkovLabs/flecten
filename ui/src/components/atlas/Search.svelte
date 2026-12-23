<script lang="ts">
  import type { AtlasEntry, AtlasSearchHit } from "../../../../shared/atlas";
  import { api, type AtlasSpace } from "../../lib/atlas/api";
  import { recentPages, titleOf, where } from "../../lib/atlas/labels";
  import type { AtlasStore } from "../../lib/atlas/store.svelte";
  import { i18n, t } from "../../lib/i18n.svelte";
  import Dialog from "../Dialog.svelte";
  import Icon from "../Icon.svelte";
  import KindIcon from "./KindIcon.svelte";

  let {atlas}: {atlas: AtlasStore} = $props();
  let query = $state("");
  let active = $state(0);
  let hits = $state.raw<AtlasSearchHit[]>([]);
  type Row = {entry: AtlasEntry & {space: AtlasSpace}; excerpt: string};
  const needle = $derived(query.trim().toLocaleLowerCase(i18n.locale));
  const openable = $derived(atlas.all.filter(e => e.kind !== "folder"));
  const rows = $derived.by<Row[]>(() => {
    const plain = (entry: AtlasEntry & {space: AtlasSpace}) => ({entry, excerpt: entry.excerpt ?? ""});
    if (!needle) return recentPages(atlas.pages, 10).map(plain);
    const titles = openable.filter(e => titleOf(e.title).toLocaleLowerCase(i18n.locale).includes(needle)).slice(0, 20).map(plain);
    const seen = new Set(titles.map(r => `${r.entry.space}:${r.entry.path}`));
    const text: Row[] = [];
    for (const hit of hits) {
      const id = `${hit.space}:${hit.path}`;
      const entry = openable.find(e => e.space === hit.space && e.path === hit.path);
      if (!entry || !hit.line || seen.has(id)) continue;
      seen.add(id);
      text.push({entry, excerpt: hit.excerpt});
    }
    return [...titles, ...text];
  });
  const total = $derived(rows.length + (needle ? 1 : 0));
  $effect(() => {
    const text = query.trim();
    active = 0;
    hits = [];
    if (!text) return;
    let live = true;
    const timer = setTimeout(() => {
      void Promise.all(atlas.spaces.map(space => api("atlas.search", {space, query: text})))
        .then(results => { if (live) hits = results.flatMap(r => r.hits); }).catch(atlas.fail);
    }, 120);
    return () => { live = false; clearTimeout(timer); };
  });
  /** The excerpt from just before the match, without the Markdown marks a line starts with. */
  function excerptOf(line: string) {
    let text = line.replaceAll("[[", "").replaceAll("]]", "");
    while (text && "#>-* ".includes(text.charAt(0))) text = text.slice(1);
    const at = text.toLocaleLowerCase(i18n.locale).indexOf(needle);
    return at > 40 ? `…${text.slice(at - 30)}` : text;
  }
  function parts(text: string) {
    const at = needle ? text.toLocaleLowerCase(i18n.locale).indexOf(needle) : -1;
    return at < 0 ? [text, "", ""] : [text.slice(0, at), text.slice(at, at + needle.length), text.slice(at + needle.length)];
  }
  const close = () => atlas.searching = false;
  async function choose(index: number) {
    const row = rows[index];
    const title = query.trim().slice(0, 200);
    if (!row && !title) return;
    close();
    if (row) { await atlas.open(row.entry, row.entry.space); return; }
    await atlas.draft({title, intent: "body"});
    await atlas.doc?.flush(true);
  }
  function keydown(event: KeyboardEvent) {
    if (event.isComposing) return;
    if (event.key === "Enter") { event.preventDefault(); void choose(active); return; }
    const step = event.key === "ArrowDown" ? 1 : event.key === "ArrowUp" ? -1 : 0;
    if (!step || !total) return;
    event.preventDefault();
    active = (active + step + total) % total;
    document.getElementById(`at-found-${active}`)?.scrollIntoView({block: "nearest"});
  }
  function focus(input: HTMLInputElement) { requestAnimationFrame(() => input.focus()); }
</script>

{#snippet marked(text: string)}
  {@const [before, match, after] = parts(text)}
  {before}{#if match}<mark>{match}</mark>{/if}{after}
{/snippet}

<div class="search">
  <Dialog title={t("Search")} onDismiss={close}>
    <input class="st-input" use:focus bind:value={query} onkeydown={keydown} role="combobox" aria-expanded="true"
      aria-controls="at-found" aria-activedescendant={total ? `at-found-${active}` : undefined}
      aria-label={t("Search")} placeholder={t("Search pages")} />
    {#if !needle && rows.length}<p class="group" aria-hidden="true">{t("Recent")}</p>{/if}
    <div class="rows" id="at-found" role="listbox" aria-label={t("Search")}>
      {#each rows as row, index (`${row.entry.space}:${row.entry.path}`)}
        <button type="button" class="at-item" class:is-active={index === active} id={`at-found-${index}`} role="option"
          aria-selected={index === active} tabindex="-1" onpointermove={() => active = index} onclick={() => choose(index)}>
          <KindIcon entry={row.entry} size="tile"/>
          <span class="found">
            <span class="at-name">{@render marked(titleOf(row.entry.title))}</span>
            {#if row.excerpt}<span class="excerpt">{@render marked(excerptOf(row.excerpt))}</span>{/if}
          </span>
          <small>{where(atlas, row.entry.space, row.entry.path)}</small>
        </button>
      {/each}
      {#if needle}
        <button type="button" class="at-item" class:is-active={active === rows.length} id={`at-found-${rows.length}`} role="option"
          aria-selected={active === rows.length} tabindex="-1" onpointermove={() => active = rows.length} onclick={() => choose(rows.length)}>
          <span class="add"><Icon name="plus" size={16}/></span><span class="at-name">{t("Create page “{0}”", [query.trim()])}</span>
        </button>
      {/if}
    </div>
    {#snippet actions()}{/snippet}
  </Dialog>
</div>

<style>
  .search { display: contents; }
  .search :global(.dialog) { width: min(640px, calc(100vw - 24px)); margin-top: 10vh; padding: 8px; }
  .search :global(.content) { gap: 8px; margin: 0; }
  .search :global(footer) { display: none; }
  .rows { max-height: min(420px, 55vh); overflow-y: auto; }
  .rows .at-item { gap: 12px; min-height: 50px; }
  .group { margin: 4px 8px 0; font-size: 12px; font-weight: 650; color: var(--muted); }
  .add { display: grid; flex: none; place-items: center; width: 34px; height: 34px; }
  .found { display: grid; flex: 1; min-width: 0; }
  .found .at-name { font-size: 14px; font-weight: 600; }
  .excerpt { font-size: 12.5px; color: var(--muted); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  mark { background: none; color: var(--accent-text); font-weight: 600; }
  small { max-width: 35%; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  @media (width >= 720px) { .search :global(h2) { position: absolute; width: 1px; height: 1px; overflow: hidden; clip-path: inset(50%); } }
</style>
