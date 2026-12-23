<script lang="ts">
  import { titleOf } from "../../lib/atlas/labels";
  import type { AtlasStore } from "../../lib/atlas/store.svelte";
  import { type AtlasNode, trail } from "../../lib/atlas/tree";
  import { t } from "../../lib/i18n.svelte";
  import { phone } from "../../lib/phone.svelte";
  import { relativeTime } from "../../lib/ui-polish";
  import FloatingMenu from "../FloatingMenu.svelte";
  import Icon from "../Icon.svelte";
  import Toolbar from "./editor/Toolbar.svelte";
  import KindIcon from "./KindIcon.svelte";
  import NodeMenu from "./NodeMenu.svelte";

  let {atlas}: {atlas: AtlasStore} = $props();
  let menu = $state<HTMLElement>();
  let hidden = $state<HTMLElement>();
  const doc = $derived(atlas.view === "doc" ? atlas.doc : undefined);
  const canvas = $derived(!!doc?.location.path.endsWith(".canvas"));
  const tools = $derived(doc ? atlas.chrome.tools : undefined);
  const forest = $derived(atlas.forest[atlas.space] ?? []);
  const nodes = $derived(atlas.current === undefined ? [] : trail(forest, atlas.current));
  const node = $derived(nodes.at(-1));
  type Crumb = {label: string; node?: AtlasNode; open: () => void};
  // Only what is above the page. The sidebar already names the project, unless it is out of sight.
  const crumbs = $derived.by(() => {
    const above = doc?.fresh ? trail(forest, atlas.place.dir) : nodes.slice(0, -1);
    const list: Crumb[] = above.map(item => ({label: titleOf(item.title), node: item, open: () => void atlas.openNode(item, atlas.space)}));
    if (atlas.space !== "project" || atlas.collapsed || phone.current)
      list.unshift({label: atlas.name(atlas.space), open: () => void atlas.go("home")});
    return list;
  });
  const middle = $derived(crumbs.slice(1, -1));
  // The page's own name, only where no big title is on screen.
  const here = $derived(!doc ? undefined : canvas ? titleOf(node?.title ?? doc.meta.title) : titleOf(doc.meta.title));
  const named = $derived(canvas || atlas.chrome.titleAway);

  let slow = $state(false);
  $effect(() => {
    if (!doc?.saving) { slow = false; return; }
    const timer = setTimeout(() => slow = true, 600);
    return () => clearTimeout(timer);
  });
  const failed = $derived(!!doc && (!!doc.theirs || (!!doc.error && doc.dirty)));
  const updated = $derived(!doc || doc.fresh ? "" : canvas ? node?.entry.updated ?? "" : doc.meta.updated ?? "");
  const selected = $derived.by(() => {
    const range = tools?.state.selection.main;
    return !!range && !range.empty;
  });
  function ask() {
    if (!doc) return;
    const range = tools?.state.selection.main;
    const text = range && !range.empty ? tools?.state.sliceDoc(range.from, range.to) : undefined;
    void atlas.chat.begin(doc, atlas.trees[doc.location.space]?.root ?? "", text ?? doc.page.body);
  }
  const turn = $derived(doc && !canvas && !doc.review ? {
    milestone: doc.meta.type === "milestone",
    run: () => doc.field("type", doc.meta.type === "milestone" ? "page" : "milestone"),
  } : undefined);
</script>

<div class="topbar">
  <header>
    <nav aria-label={t("Breadcrumbs")}>
      {#each crumbs as item, index}
        {@const inner = index > 0 && index < crumbs.length - 1}
        {#if index}<span class="slash" class:inner aria-hidden="true">/</span>{/if}
        {#if index === 1 && middle.length}
          <button type="button" class="crumb more" aria-haspopup="menu" aria-label={t("Show all parent pages")} onclick={e => hidden = e.currentTarget}>...</button>
          <span class="slash more" aria-hidden="true">/</span>
        {/if}
        <button type="button" class="crumb" class:inner onclick={item.open}>
          {#if item.node}<KindIcon entry={item.node.entry}/>{/if}<span class="text">{item.label}</span>
        </button>
      {/each}
      {#if here !== undefined}
        <span class="here" class:named aria-hidden={named ? undefined : "true"}>
          {#if crumbs.length}<span class="slash">/</span>{/if}
          <span class="crumb current" aria-current="page">
            {#if node}<KindIcon entry={node.entry}/>{/if}<span class="text">{here}</span>
          </span>
        </span>
      {/if}
    </nav>
    {#if tools && !phone.current}<div class="center"><Toolbar {tools}/></div>{/if}
    <div class="end">
      <span class="status" class:failed role="status">{failed ? t("Not saved") : slow ? t("Saving…") : ""}</span>
      {#if doc}
        <span class="slot">
          <button type="button" class="ask" disabled={!doc.page.body.trim()} onmousedown={e => e.preventDefault()} onclick={ask}>
            <Icon name="brain" size={15}/><span>{selected ? t("Ask about selection") : t("Ask agent")}</span>
          </button>
          <!-- Holds the longer label's width, so selecting text never moves the toolbar. -->
          {#if !phone.current}<span class="ask ghost" aria-hidden="true"><Icon name="brain" size={15}/>{t("Ask about selection")}</span>{/if}
        </span>
      {/if}
      {#if doc}
        <button type="button" class="at-icon" aria-haspopup="menu" aria-label={t("More actions")} data-tooltip={t("More actions")} onclick={e => menu = e.currentTarget}><Icon name="more" size={16}/></button>
      {/if}
    </div>
  </header>
</div>
{#if menu}
  <NodeMenu {atlas} space={atlas.space} {node} anchor={menu} {turn} onClose={() => menu = undefined}
    addProperty={doc && !canvas ? atlas.chrome.addProperty : undefined}
    note={updated ? t("Edited {0}", [relativeTime(updated)]) : undefined} />
{/if}
{#if hidden}
  <FloatingMenu anchor={hidden} class="at-menu" role="menu" label={t("Show all parent pages")} width={240} preferred="below" onClose={() => hidden = undefined}>
    {#each middle as item}
      <button type="button" class="at-item" role="menuitem" tabindex="-1" onclick={() => { hidden = undefined; item.open(); }}>
        {#if item.node}<KindIcon entry={item.node.entry}/>{/if}{item.label}
      </button>
    {/each}
  </FloatingMenu>
{/if}

<style>
  .topbar { flex: none; container-type: inline-size; }
  header { display: grid; grid-template-columns: minmax(0, 1fr) auto minmax(max-content, 1fr); align-items: center; column-gap: 12px; padding: 0 12px; }
  nav { grid-column: 1; grid-row: 1; display: flex; align-items: center; gap: 2px; min-width: 0; min-height: 48px; overflow: hidden; container-type: inline-size; }
  .center { grid-column: 2; grid-row: 1; }
  .end { grid-column: 3; grid-row: 1; display: flex; align-items: center; justify-content: flex-end; gap: 4px; min-width: 0; }
  .crumb { display: flex; flex: 0 1 auto; align-items: center; gap: 6px; min-width: 24px; max-width: 24ch; min-height: 28px; padding: 0 6px; border-radius: calc(6px * var(--round)); font-size: 13px; color: var(--text-2); white-space: nowrap; }
  button.crumb:hover { background: var(--raised-hover); color: var(--text); }
  .text { overflow: hidden; text-overflow: ellipsis; }
  .slash { flex: none; color: var(--muted); font-size: 13px; }
  .here { display: flex; align-items: center; gap: 2px; min-width: 0; opacity: 0; transition: opacity 150ms; }
  .here.named { opacity: 1; }
  .current { color: var(--text); }
  .more { display: none; }
  .status { min-width: 0; margin-inline-end: 4px; overflow: hidden; font-size: 12.5px; color: var(--muted); white-space: nowrap; text-overflow: ellipsis; }
  .status.failed { color: var(--warning); }
  .slot { display: grid; justify-items: end; }
  .slot > * { grid-area: 1 / 1; }
  .ask.ghost { visibility: hidden; }
  .ask { display: inline-flex; flex: none; align-items: center; gap: 6px; height: 30px; padding: 0 12px 0 10px; border-radius: calc(8px * var(--round)); font-size: 13px; font-weight: 600; white-space: nowrap; color: var(--accent-text); background: color-mix(in srgb, var(--atlas) 15%, transparent); transition: background-color 120ms; }
  .ask:hover:not(:disabled) { background: color-mix(in srgb, var(--atlas) 25%, transparent); }
  .ask:active:not(:disabled) { transform: scale(0.96); }
  .ask:disabled { opacity: 0.45; }
  @container (width < 320px) {
    .inner { display: none; }
    button.more { display: flex; flex: none; }
    span.slash.more { display: inline; }
    .crumb { max-width: 16ch; }
  }
  /* Too narrow for one row: the tools take their own, lined up with the text below. */
  @container (width < 880px) {
    header { grid-template-columns: minmax(0, 1fr) auto; }
    .end { grid-column: 2; }
    .center { grid-column: 1 / -1; grid-row: 2; display: flex; align-items: center; width: min(100%, calc(72ch + 2 * var(--at-gutter))); height: 40px; margin: 0 auto; padding-inline: calc(var(--at-gutter) - 8px) 0; font-size: 16px; }
  }
  @media (width < 720px) { button.crumb, .ask { min-height: 44px; } }
  @media (prefers-reduced-motion: reduce) { .here, .ask { transition: none; } .ask:active:not(:disabled) { transform: none; } }
</style>
