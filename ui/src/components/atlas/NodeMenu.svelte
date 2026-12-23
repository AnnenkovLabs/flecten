<script lang="ts">
  import { untrack } from "svelte";
  import { copyLink, move, remove, sendPage } from "../../lib/atlas/actions";
  import type { AtlasSpace } from "../../lib/atlas/api";
  import type { AtlasStore } from "../../lib/atlas/store.svelte";
  import type { AtlasNode } from "../../lib/atlas/tree";
  import { t } from "../../lib/i18n.svelte";
  import { useLines } from "../../lib/lines/store.svelte";
  import FloatingMenu from "../FloatingMenu.svelte";
  import Icon from "../Icon.svelte";
  import MovePicker from "./MovePicker.svelte";

  /** `node` is missing for a draft that is not on disk yet. */
  let {atlas, space, node, anchor, point, onClose, onRename, turn, addProperty, note}: {
    atlas: AtlasStore; space: AtlasSpace; node?: AtlasNode | undefined; anchor: HTMLElement;
    point?: {x: number; y: number} | undefined; onClose: () => void;
    onRename?: () => void;
    /** Present on the page's own menu: switches it between a page and a milestone. */
    turn?: {milestone: boolean; run: () => void} | undefined;
    addProperty?: ((anchor: HTMLElement) => void) | undefined;
    /** Quiet last line: what the menu's owner knows about the thing. */
    note?: string | undefined;
  } = $props();
  const lines = useLines();
  let moving = $state(false);
  // The menu keeps the node it was opened for while the tree is rebuilt under it.
  const target = untrack(() => node);
  function close() { if (!moving) onClose(); }
  function run(action: () => void) { onClose(); action(); }
  function discard() {
    onClose();
    if (target) void remove(atlas, space, target);
    else void atlas.go("home");
  }
</script>

{#if moving && target}
  <MovePicker {atlas} {space} node={target} {anchor} {point} {onClose}
    choose={dir => run(() => void move(atlas, space, target, dir))} />
{:else}
  <FloatingMenu {anchor} {point} class="at-menu" role="menu" label={t("Actions")} width={220} preferred="below" onClose={close}>
    {#if onRename}
      <button class="at-item" role="menuitem" tabindex="-1" onclick={() => run(onRename)}><Icon name="edit" size={15}/>{t("Rename")}</button>
    {/if}
    {#if target && target.kind !== "board"}
      <button class="at-item" role="menuitem" tabindex="-1" onclick={() => moving = true}><Icon name="folder" size={15}/>{t("Move to")}</button>
    {/if}
    {#if target?.kind === "page"}
      <button class="at-item" role="menuitem" tabindex="-1" onclick={() => run(() => void copyLink(atlas, {...target.entry, space}))}><Icon name="copy" size={15}/>{t("Copy link")}</button>
    {/if}
    {#if addProperty}
      <button class="at-item" role="menuitem" tabindex="-1" onclick={() => run(() => addProperty(anchor))}><Icon name="plus" size={15}/>{t("Add property")}</button>
    {/if}
    {#if turn}
      <button class="at-item" role="menuitem" tabindex="-1" onclick={() => run(turn.run)}><Icon name={turn.milestone ? "file" : "star"} size={15}/>{turn.milestone ? t("Turn into page") : t("Turn into milestone")}</button>
    {/if}
    {#if target?.kind === "page" && lines?.list.length}
      <button class="at-item" role="menuitem" tabindex="-1" onclick={() => run(() => void sendPage(atlas, lines, space, target, anchor))}><Icon name="lines" size={15}/>{t("Send to line")}</button>
    {/if}
    <button class="at-item" role="menuitem" tabindex="-1" onclick={discard}><Icon name="trash" size={15}/>{t("Delete")}</button>
    {#if note}<p>{note}</p>{/if}
  </FloatingMenu>
{/if}

<style>
  p { margin: 4px 0 0; padding: 8px 8px 4px; border-top: 1px solid var(--line); font-size: 12px; color: var(--muted); }
</style>
