<script lang="ts">
  import { onMount } from "svelte";
  import { createBoard } from "../../lib/atlas/actions";
  import type { AtlasStore } from "../../lib/atlas/store.svelte";
  import { t } from "../../lib/i18n.svelte";
  import { phone, swipeClose } from "../../lib/phone.svelte";
  import { matchesShortcutKey } from "../../lib/thread-shortcuts";
  import BoardView from "./BoardView.svelte";
  import Canvas from "./Canvas.svelte";
  import Empty from "./Empty.svelte";
  import Home from "./Home.svelte";
  import Memory from "./Memory.svelte";
  import Notices from "./Notices.svelte";
  import Page from "./Page.svelte";
  import Roadmap from "./Roadmap.svelte";
  import Search from "./Search.svelte";
  import Sidebar from "./Sidebar.svelte";
  import TopBar from "./TopBar.svelte";
  import Trash from "./Trash.svelte";
  import { listSeat } from "../../lib/themes/flexure/guest.svelte";
  import "./atlas.css";

  let {atlas}: {atlas: AtlasStore} = $props();
  const doc = $derived(atlas.view === "doc" ? atlas.doc : undefined);
  const close = () => atlas.drawer = false;
  function key(event: KeyboardEvent) {
    if (event.defaultPrevented || document.querySelector("dialog[open]")) return;
    if (event.key === "Escape") { close(); return; }
    if (!(event.metaKey || event.ctrlKey)) return;
    const pressed = (letter: string) => matchesShortcutKey(event, letter, `Key${letter.toUpperCase()}`);
    if (pressed("b")) { event.preventDefault(); atlas.toggleNav(); return; }
    // With text selected in the editor, Ctrl+K makes a link there.
    const linking = event.target instanceof Element && !!event.target.closest(".cm-editor") && !window.getSelection()?.isCollapsed;
    if ((pressed("k") && !event.shiftKey && !linking) || pressed("o") || (pressed("f") && event.shiftKey)) {
      event.preventDefault();
      atlas.searching = true;
    }
  }
  onMount(() => {
    void atlas.load().then(async () => {
      if (atlas.doc) void atlas.doc.reload();
      else if (atlas.view === "board" && atlas.board) {
        const entry = atlas.entries(atlas.space).find(e => e.path === atlas.board);
        if (entry) await atlas.open(entry);
      }
    });
    const flush = () => void atlas.doc?.flush();
    window.addEventListener("pagehide", flush);
    return () => window.removeEventListener("pagehide", flush);
  });
</script>

<svelte:window onkeydown={key} />
<div class="atlas">
  {#if phone.current && atlas.drawer}
    <button class="scrim" aria-label={t("Close")} onclick={close}></button>
  {/if}
  {#if phone.current ? atlas.drawer : listSeat.offered || !atlas.collapsed}
    <aside class="atlas-side" use:swipeClose={close} {@attach listSeat.take}><Sidebar {atlas} /></aside>
  {/if}
  <section class="content" inert={phone.current && atlas.drawer}>
    <!-- A board has its own header; the bar only adds the way back when the sidebar is out of sight. -->
    {#if atlas.view === "doc" || (atlas.view === "board" && (phone.current || atlas.collapsed))}<TopBar {atlas} />{/if}
    <Notices {atlas} />
    {#if atlas.view === "home"}<Home {atlas} />
    {:else if atlas.view === "roadmap"}<Roadmap {atlas} />
    {:else if atlas.view === "memory"}<Memory {atlas} />
    {:else if atlas.view === "trash"}<Trash {atlas} />
    {:else if atlas.view === "board"}
      {#if atlas.boardReady}
        <BoardView {atlas} />
      {:else if !atlas.board}
        <div class="at-scroll">
          <Empty icon="kanban" text={t("A board keeps tasks in columns, and each task can start a chat.")}>
            <button type="button" class="st-btn st-btn--primary" onclick={() => void createBoard(atlas, t("Board"))}>{t("New board")}</button>
          </Empty>
        </div>
      {/if}
    {:else if doc}
      {#key doc}
        {#if doc.location.path.endsWith(".canvas")}<Canvas {doc} {atlas} />
        {:else}<Page {doc} {atlas} />{/if}
      {/key}
    {/if}
  </section>
  {#if atlas.searching}<Search {atlas} />{/if}
</div>

<style>
  aside { flex: none; display: flex; flex-direction: column; width: 264px; min-height: 0; background: var(--sidebar); border-inline-end: 1px solid var(--line); }
  .content { display: flex; flex: 1; flex-direction: column; min-width: 0; min-height: 0; position: relative; }
  .scrim { position: absolute; inset: 0; background: color-mix(in srgb, var(--sidebar) 68%, transparent); z-index: 8; }
  @media (width < 720px) { aside { position: absolute; inset: 0 auto 0 0; z-index: 9; width: min(320px, 88vw); } }
</style>
