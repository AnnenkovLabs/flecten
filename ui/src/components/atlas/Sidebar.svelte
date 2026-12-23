<script lang="ts">
  import { SvelteSet } from "svelte/reactivity";
  import { move } from "../../lib/atlas/actions";
  import type { AtlasSpace } from "../../lib/atlas/api";
  import type { AtlasStore } from "../../lib/atlas/store.svelte";
  import { keyOf, trail } from "../../lib/atlas/tree";
  import { t } from "../../lib/i18n.svelte";
  import { shortcutLabel } from "../../lib/platform";
  import type { IconName } from "../../lib/types";
  import Icon from "../Icon.svelte";
  import Tree from "./Tree.svelte";

  let {atlas}: {atlas: AtlasStore} = $props();
  const UNFOLDED = "flecten.atlas.unfolded";
  const FOLDED = "flecten.atlas.folded";
  function stored(key: string) {
    try {
      const value: unknown = JSON.parse(localStorage.getItem(key) ?? "[]");
      return new SvelteSet(Array.isArray(value) ? value.filter(v => typeof v === "string") : []);
    } catch {
      return new SvelteSet<string>();
    }
  }
  const unfolded = stored(UNFOLDED);
  const folded = stored(FOLDED);
  let over = $state("");
  $effect(() => { localStorage.setItem(UNFOLDED, JSON.stringify([...unfolded])); });
  $effect(() => { localStorage.setItem(FOLDED, JSON.stringify([...folded])); });
  // The tree unfolds to the open page, once per page, so folding it again stays folded.
  let shown = "";
  $effect(() => {
    const key = atlas.current;
    if (!key) return;
    const path = trail(atlas.forest[atlas.space] ?? [], keyOf(key));
    const mark = `${atlas.space}:${key}`;
    if (!path.length || shown === mark) return;
    shown = mark;
    for (const node of path.slice(0, -1)) unfolded.add(`${atlas.space}:${node.key}`);
  });

  type Link = {view: "home" | "roadmap" | "memory" | "trash"; label: string; icon: IconName};
  const places = $derived<Link[]>([
    {view: "home", label: t("Home"), icon: "inbox"},
    ...(atlas.milestones.length ? [{view: "roadmap" as const, label: t("Roadmap"), icon: "compass" as const}] : []),
  ]);
  const keeps = $derived<Link[]>([
    ...(atlas.space !== "server" ? [{view: "memory" as const, label: t("Memory"), icon: "brain" as const}] : []),
    {view: "trash", label: t("Trash"), icon: "trash"},
  ]);
  const fold = (space: AtlasSpace) => folded.has(space) ? folded.delete(space) : folded.add(space);
  function add(space?: AtlasSpace) {
    if (space) folded.delete(space);
    atlas.drawer = false;
    void atlas.draft(space ? {space} : {});
  }
  function dropTop(event: DragEvent, space: AtlasSpace) {
    over = "";
    const key = event.dataTransfer?.getData(`application/x-atlas-node-${space}`);
    const node = key ? trail(atlas.forest[space] ?? [], key).at(-1) : undefined;
    if (!node) return;
    event.preventDefault();
    void move(atlas, space, node, "");
  }
  /** Arrows walk the rows; left and right fold them. */
  function keys(event: KeyboardEvent & {currentTarget: HTMLElement}) {
    const target = event.target;
    if (!(target instanceof HTMLButtonElement) || !target.classList.contains("name")) return;
    const names = [...event.currentTarget.querySelectorAll<HTMLButtonElement>(".name")];
    const step = event.key === "ArrowDown" ? 1 : event.key === "ArrowUp" ? -1 : 0;
    if (step) {
      event.preventDefault();
      names[names.indexOf(target) + step]?.focus();
      return;
    }
    if (event.key !== "ArrowRight" && event.key !== "ArrowLeft") return;
    const chevron = target.closest(".row")?.querySelector<HTMLButtonElement>("button.lead");
    if (chevron?.getAttribute("aria-expanded") === (event.key === "ArrowRight" ? "false" : "true")) chevron.click();
  }
</script>

{#snippet link(item: Link)}
  <button type="button" class="link" class:is-active={atlas.view === item.view} aria-current={atlas.view === item.view ? "page" : undefined}
    onclick={() => void atlas.go(item.view)}><Icon name={item.icon} size={16}/><span>{item.label}</span></button>
{/snippet}

<div class="top">
  <button type="button" class="search" onclick={() => { atlas.drawer = false; atlas.searching = true; }}>
    <Icon name="search" size={15}/><span>{t("Search")}</span><kbd>{shortcutLabel("k")}</kbd>
  </button>
  <button type="button" class="new" aria-label={t("New page")} data-tooltip={t("New page")} onclick={() => add()}>
    <Icon name="plus" size={18} stroke={2}/>
  </button>
</div>
<div class="places">{#each places as item (item.view)}{@render link(item)}{/each}</div>
<!-- svelte-ignore a11y_no_noninteractive_element_interactions (Arrow keys move between the row buttons inside.) -->
<nav class="at-scroll" aria-label={t("Pages")} onkeydown={keys}>
  {#each atlas.spaces as space (space)}
    <section>
      <div class="head" class:over={over === space} class:folded={folded.has(space)} role="presentation"
        ondragover={e => { if (e.dataTransfer?.types.includes(`application/x-atlas-node-${space}`)) { e.preventDefault(); over = space; } }}
        ondragleave={() => over = ""} ondrop={e => dropTop(e, space)}>
        <button type="button" class="section" aria-expanded={!folded.has(space)} onclick={() => fold(space)}>
          {#if space === "server"}<Icon name="server" size={13}/>{/if}<span>{atlas.name(space)}</span>
          <span class="turn" aria-hidden="true"><Icon name={folded.has(space) ? "chevron-right" : "chevron-down"} size={12}/></span>
        </button>
        <button type="button" class="at-icon add" aria-label={t("New page in {0}", [atlas.name(space)])} data-tooltip={t("New page")}
          onclick={() => add(space)}><Icon name="plus" size={15}/></button>
      </div>
      {#if !folded.has(space)}
        <Tree {atlas} {space} {unfolded}/>
        {#if atlas.trees[space] && !atlas.forest[space]?.length}
          <button type="button" class="none" onclick={() => add(space)}><Icon name="plus" size={14}/><span>{t("No pages yet")}</span></button>
        {/if}
      {/if}
    </section>
  {/each}
</nav>
<div class="bottom">{#each keeps as item (item.view)}{@render link(item)}{/each}</div>

<style>
  .top { display: flex; gap: 6px; padding: 10px 8px 8px; }
  .search { display: flex; flex: 1; align-items: center; gap: 8px; min-width: 0; height: 34px; padding: 0 8px; border-radius: calc(8px * var(--round)); background: var(--raised); box-shadow: inset 0 0 0 1px var(--line); color: var(--muted); font-size: 13px; }
  .search span { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  kbd { margin-inline-start: auto; font: 500 11px var(--font); white-space: nowrap; }
  .new { display: grid; flex: none; place-items: center; width: 34px; height: 34px; border-radius: calc(8px * var(--round)); background: color-mix(in srgb, var(--primary) 16%, var(--sidebar)); color: var(--accent-text); }
  .search:hover { background: var(--raised-hover); color: var(--text); }
  .new:hover { background: color-mix(in srgb, var(--primary) 28%, var(--sidebar)); }

  /* Glyphs of the places stand on the section names' edge, 14px. */
  .places { display: grid; gap: 1px; padding: 0 8px; }
  .link { display: flex; align-items: center; gap: 8px; min-width: 0; min-height: 30px; padding: 0 6px; border-radius: calc(6px * var(--round)); font-size: 13.5px; font-weight: 500; color: var(--text-2); }
  .link:hover { background: var(--at-hover); color: var(--text); }
  .link.is-active { background: var(--at-selected); color: var(--text); font-weight: 600; }
  .link span { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }

  /* The line under the tree shows only while rows are left below it: the cover scrolls with them. */
  nav { margin-top: 6px; padding: 0 8px 12px; background: linear-gradient(var(--sidebar), var(--sidebar)) bottom / 100% 2px no-repeat local, linear-gradient(var(--line-strong), var(--line-strong)) bottom / 100% 1px no-repeat; }
  section { margin-top: 18px; }
  section + section { margin-top: 24px; }
  .head { display: flex; align-items: center; gap: 4px; min-height: 30px; padding-inline-end: 4px; border-radius: calc(6px * var(--round)); }
  .head.over { box-shadow: inset 0 0 0 1px var(--primary); }
  .section { display: flex; flex: 1; align-items: center; gap: 6px; min-width: 0; min-height: 30px; padding: 0 6px; border-radius: calc(6px * var(--round)); text-align: start; font-size: 12.5px; font-weight: 650; color: var(--text); }
  .section span:not(.turn) { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .turn { display: grid; flex: none; color: var(--muted); }
  .add { min-width: 24px; height: 24px; }
  .head:not(:hover, :focus-within) .add, .head:not(:hover, :focus-within, .folded) .turn { opacity: 0; }
  .none { display: flex; align-items: center; width: 100%; min-height: 30px; padding-inline: 24px 8px; border-radius: calc(6px * var(--round)); text-align: start; font-size: 13px; color: var(--muted); }
  .none span { padding-inline-start: 10px; }
  .none:hover { background: var(--at-hover); color: var(--text); }

  .bottom { display: flex; flex-wrap: wrap; gap: 4px; padding: 6px 8px 10px; }
  .bottom .link { flex: 1 1 auto; }

  @media (pointer: coarse) {
    .head:not(:hover, :focus-within) .add { opacity: 1; }
  }
  @media (pointer: coarse), (width < 720px) {
    .search { height: 44px; }
    .new { width: 44px; height: 44px; }
    kbd { display: none; }
    .link, .section, .none { min-height: 44px; }
    .add { min-width: 44px; height: 44px; }
  }
</style>
