<script lang="ts">
  import { onMount } from "svelte";
  import type { AtlasSpace } from "../../lib/atlas/api";
  import { titleOf } from "../../lib/atlas/labels";
  import type { AtlasStore } from "../../lib/atlas/store.svelte";
  import { type AtlasNode, parentDir } from "../../lib/atlas/tree";
  import { i18n, t } from "../../lib/i18n.svelte";
  import FloatingMenu from "../FloatingMenu.svelte";
  import Icon from "../Icon.svelte";
  import KindIcon from "./KindIcon.svelte";

  let {atlas, space, node, anchor, point, choose, onClose}: {
    atlas: AtlasStore; space: AtlasSpace; node: AtlasNode; anchor: HTMLElement;
    point?: {x: number; y: number} | undefined; choose: (dir: string) => void; onClose: () => void;
  } = $props();
  let query = $state("");
  let active = $state(0);
  let input: HTMLInputElement;
  const inside = (key: string) => key === node.key || key.startsWith(`${node.key}/`);
  const targets = $derived.by(() => {
    const needle = query.trim().toLocaleLowerCase(i18n.locale);
    const here = parentDir(node.path);
    const pages: AtlasNode[] = [];
    const walk = (list: AtlasNode[]) => {
      for (const item of list) {
        if ((item.kind === "page" || item.kind === "folder") && !inside(item.key)) pages.push(item);
        walk(item.children);
      }
    };
    walk(atlas.forest[space] ?? []);
    const rows = [
      {dir: "", title: t("Top level"), path: "", icon: "", kind: "folder" as const},
      ...pages.map(item => ({
        dir: item.key, title: titleOf(item.title), path: parentDir(item.path),
        icon: item.entry.icon ?? "", kind: item.kind,
      })),
    ];
    return rows.filter(row => row.dir !== here && row.title.toLocaleLowerCase(i18n.locale).includes(needle));
  });
  function keydown(event: KeyboardEvent) {
    if (event.key === "Escape") { event.preventDefault(); event.stopPropagation(); anchor.focus(); onClose(); return; }
    if (event.key === "Enter" && !event.isComposing) {
      event.preventDefault();
      const row = targets[active];
      if (row) choose(row.dir);
      return;
    }
    const step = event.key === "ArrowDown" ? 1 : event.key === "ArrowUp" ? -1 : 0;
    if (!step || !targets.length) return;
    event.preventDefault();
    active = (active + step + targets.length) % targets.length;
  }
  onMount(() => { requestAnimationFrame(() => input?.focus()); });
</script>

<FloatingMenu {anchor} {point} label={t("Move to")} width={300} maxHeight={360} preferred="below" {onClose}>
  <div class="move">
    <input class="st-input" bind:this={input} bind:value={query} oninput={() => active = 0} onkeydown={keydown}
      role="combobox" aria-expanded="true" aria-controls="at-move-list" aria-activedescendant={targets[active] ? `at-move-${active}` : undefined}
      aria-label={t("Move to")} placeholder={t("Move to page")} />
    <div class="rows" id="at-move-list" role="listbox" aria-label={t("Move to")}>
      {#each targets as row, index (row.dir)}
        <button type="button" class="at-item" class:is-active={index === active} id={`at-move-${index}`} role="option"
          aria-selected={index === active} tabindex="-1" onpointermove={() => active = index} onclick={() => choose(row.dir)}>
          {#if row.dir}<KindIcon entry={{kind: row.kind, icon: row.icon}}/>{:else}<span class="top-level"><Icon name="layers" size={15}/></span>{/if}
          <span class="at-name">{row.title}</span><small>{row.path}</small>
        </button>
      {:else}<p class="at-meta">{t("No results")}</p>{/each}
    </div>
  </div>
</FloatingMenu>
<style>
  .move { display: flex; flex-direction: column; gap: 4px; min-height: 0; padding: 6px; }
  .rows { overflow-y: auto; min-height: 0; }
  p { padding: 8px; }
  .top-level { display: grid; place-items: center; width: 18px; }
  small { max-width: 45%; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
</style>
