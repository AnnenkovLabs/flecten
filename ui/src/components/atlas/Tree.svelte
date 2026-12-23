<script lang="ts">
  import { tick } from "svelte";
  import type { SvelteSet } from "svelte/reactivity";
  import { move, rename } from "../../lib/atlas/actions";
  import type { AtlasSpace } from "../../lib/atlas/api";
  import { titleOf } from "../../lib/atlas/labels";
  import type { AtlasStore } from "../../lib/atlas/store.svelte";
  import { type AtlasNode, rank, trail } from "../../lib/atlas/tree";
  import { t } from "../../lib/i18n.svelte";
  import Icon from "../Icon.svelte";
  import KindIcon from "./KindIcon.svelte";
  import NodeMenu from "./NodeMenu.svelte";

  /** One space's pages. `unfolded` holds "space:key" and is shared by the sidebar. */
  let {atlas, space, unfolded}: {atlas: AtlasStore; space: AtlasSpace; unfolded: SvelteSet<string>} = $props();
  let menu = $state<{node: AtlasNode; anchor: HTMLElement; point?: {x: number; y: number}}>();
  let renaming = $state("");
  let over = $state("");
  const id = (key: string) => `${space}:${key}`;
  const toggle = (key: string) => unfolded.has(id(key)) ? unfolded.delete(id(key)) : unfolded.add(id(key));

  function context(event: MouseEvent & {currentTarget: HTMLElement}, node: AtlasNode) {
    event.preventDefault();
    const anchor = event.currentTarget.querySelector<HTMLElement>(".name") ?? event.currentTarget;
    menu = {node, anchor, point: {x: event.clientX, y: event.clientY}};
  }
  function select(input: HTMLInputElement) { input.focus(); input.select(); }
  function commit(node: AtlasNode, value: string) {
    if (renaming !== node.key) return;
    renaming = "";
    void rename(atlas, space, node, value);
  }
  async function renameKey(event: KeyboardEvent & {currentTarget: HTMLInputElement}, node: AtlasNode) {
    if (event.isComposing || (event.key !== "Enter" && event.key !== "Escape")) return;
    event.preventDefault();
    event.stopPropagation();
    const row = event.currentTarget.closest(".row");
    if (event.key === "Enter") commit(node, event.currentTarget.value);
    else renaming = "";
    await tick();
    row?.querySelector<HTMLElement>(".name")?.focus();
  }
  function drag(event: DragEvent, node: AtlasNode) {
    event.dataTransfer?.setData("application/x-atlas-page", node.path);
    event.dataTransfer?.setData(`application/x-atlas-node-${space}`, node.key);
  }
  /** The dragged page is named in the data type, so only this space's tree accepts it. */
  const takes = (event: DragEvent) => !!event.dataTransfer?.types.includes(`application/x-atlas-node-${space}`);
  function enter(event: DragEvent, key: string, node: AtlasNode) {
    if (!takes(event) || (node.kind !== "page" && node.kind !== "folder")) return;
    event.preventDefault();
    over = key;
  }
  function drop(event: DragEvent, dir: string) {
    over = "";
    if (!takes(event)) return;
    event.preventDefault();
    const key = event.dataTransfer?.getData(`application/x-atlas-node-${space}`) ?? "";
    const node = trail(atlas.forest[space] ?? [], key).at(-1);
    if (!node) return;
    if (dir) unfolded.add(id(dir));
    void move(atlas, space, node, dir);
  }
  function add(node: AtlasNode) {
    unfolded.add(id(node.key));
    atlas.drawer = false;
    void atlas.draft({space, dir: node.key});
  }
</script>

{#snippet row(node: AtlasNode, depth: number, gap: boolean)}
  {@const title = titleOf(node.title)}
  {@const active = atlas.space === space && atlas.current === node.key}
  {@const open = unfolded.has(id(node.key))}
  {@const parent = node.kind === "page" || node.kind === "folder"}
  <div class="row" class:active class:gap class:over={over === node.key} role="presentation" style:--depth={depth}
    draggable={node.kind !== "board" && renaming !== node.key}
    ondragstart={e => drag(e, node)} ondragover={e => enter(e, node.key, node)} ondragleave={() => over = ""}
    ondrop={e => drop(e, node.key)} oncontextmenu={e => context(e, node)}>
    {#if node.children.length}
      <button type="button" class="lead" aria-expanded={open} aria-label={open ? t("Fold {0}", [title]) : t("Unfold {0}", [title])} onclick={() => toggle(node.key)}>
        <Icon name={open ? "chevron-down" : "chevron-right"} size={12} stroke={2}/>
      </button>
    {/if}
    <span class="mark"><KindIcon entry={node.entry}/></span>
    {#if renaming === node.key}
      <input class="st-input" aria-label={t("Rename")} value={node.title} maxlength={node.kind === "board" ? 80 : 200}
        use:select onkeydown={e => renameKey(e, node)} onblur={e => commit(node, e.currentTarget.value)} />
    {:else}
      <button type="button" class="name" aria-current={active ? "page" : undefined}
        onclick={() => { atlas.drawer = false; void atlas.openNode(node, space); }}><span>{title}</span></button>
      <span class="actions">
        <button type="button" class="at-icon" aria-haspopup="menu" aria-label={t("More actions for {0}", [title])}
          onclick={e => menu = {node, anchor: e.currentTarget}}><Icon name="more" size={15}/></button>
        {#if parent}
          <button type="button" class="at-icon" aria-label={t("Add a subpage to {0}", [title])} data-tooltip={t("Add a subpage")}
            onclick={() => add(node)}><Icon name="plus" size={15}/></button>
        {/if}
      </span>
    {/if}
  </div>
  {#if open && node.children.length}
    <div class="kids" style:--depth={depth}>
      {#each node.children as child (child.key)}{@render row(child, depth + 1, false)}{/each}
    </div>
  {/if}
{/snippet}

{#each atlas.forest[space] ?? [] as node, index (node.key)}
  {@const above = atlas.forest[space]?.[index - 1]}
  {@render row(node, 0, !!above && rank(above) !== rank(node))}
{/each}
<!-- A list of one: the menu keeps what it was opened for while it closes and runs its action. -->
{#each menu ? [menu] : [] as opened (opened)}
  <NodeMenu {atlas} {space} node={opened.node} anchor={opened.anchor} point={opened.point}
    onClose={() => menu = undefined} onRename={() => renaming = opened.node.key} />
{/each}

<style>
  /* Position says what belongs to what. From the row's edge (8px in): glyphs at 22 + 18 per level, names 24px
     after their glyph, the chevron and the line under it centred 9px before the glyph. */
  .row { position: relative; display: flex; align-items: center; min-height: 30px; padding-inline-end: 4px; border-radius: calc(6px * var(--round)); color: var(--text-2); font-size: 13.5px; font-weight: 500; }
  .row.gap { margin-top: 10px; }
  .row:hover { background: var(--at-hover); color: var(--text); }
  .row.active { background: var(--at-selected); color: var(--text); font-weight: 600; }
  .row.over { box-shadow: inset 0 0 0 1px var(--primary); }
  .lead { position: absolute; z-index: 2; inset-inline-start: calc(1px + var(--depth) * 18px); display: grid; place-items: center; width: 24px; height: 28px; border-radius: calc(6px * var(--round)); color: var(--muted); }
  .lead:hover { background: var(--raised-hover); color: var(--text); }
  .mark { position: absolute; inset-inline-start: calc(22px + var(--depth) * 18px); display: grid; pointer-events: none; }
  .name { flex: 1; min-width: 0; align-self: stretch; padding-inline-start: calc(46px + var(--depth) * 18px); border-radius: calc(6px * var(--round)); text-align: start; }
  .name span { display: block; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  input { flex: 1; min-width: 0; min-height: 26px; margin-inline-start: calc(44px + var(--depth) * 18px); }
  .actions { display: flex; flex: none; }
  .actions .at-icon { min-width: 24px; height: 24px; }
  .row:not(:hover, :focus-within) .actions { position: absolute; inset-inline-end: 0; opacity: 0; pointer-events: none; }
  @media (pointer: coarse) {
    .row:not(:hover, :focus-within) .actions { position: static; opacity: 1; pointer-events: auto; }
  }
  @media (pointer: coarse), (width < 720px) {
    .row { min-height: 44px; }
    .lead { inset-inline-start: calc(-9px + var(--depth) * 18px); width: 44px; height: 44px; }
    .actions .at-icon { min-width: 44px; height: 44px; }
  }
  .kids { position: relative; }
  .kids::before { content: ""; position: absolute; z-index: 1; inset-block: 0; inset-inline-start: calc(13px + var(--depth) * 18px); width: 1px; background: var(--line-strong); pointer-events: none; }
</style>
