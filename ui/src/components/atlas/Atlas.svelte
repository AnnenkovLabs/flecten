<script lang="ts">
  import { onMount, tick } from "svelte";
  import { phone, swipeClose } from "../../lib/phone.svelte";
  import { t } from "../../lib/i18n.svelte";
  import type { AtlasStore } from "../../lib/atlas/store.svelte";
  import { label, spaceLabel } from "../../lib/atlas/labels";
  import { matches } from "../../lib/atlas/links";
  import Dialog from "../Dialog.svelte";
  import KanbanPanel from "../kanban/KanbanPanel.svelte";
  import Navigator from "./Navigator.svelte";
  import Page from "./Page.svelte";
  import Canvas from "./Canvas.svelte";
  import Roadmap from "./Roadmap.svelte";
  import Memory from "./Memory.svelte";
  import Unfinished from "./Unfinished.svelte";
  import "./atlas.css";

  let { atlas, onAgent }: { atlas: AtlasStore; onAgent: () => void } = $props();
  let nav = $state<Navigator>();
  let title = $state("");
  let query = $state("");
  let busy = $state(false);
  const results = $derived(matches(atlas.pages, query));
  const doc = $derived(atlas.doc);
  const close = () => atlas.drawer = false;
  function focus(input: HTMLInputElement) { input.focus(); }
  function dismiss() { title = ""; atlas.createKind = undefined; }
  async function create(event: SubmitEvent) {
    event.preventDefault();
    if (!atlas.createKind || busy || !title.trim()) return;
    busy = true;
    await atlas.create(atlas.createKind, title.trim());
    busy = false;
    if (!atlas.createKind) title = "";
  }
  async function key(event: KeyboardEvent) {
    if (event.defaultPrevented || document.querySelector("dialog[open]")) return;
    if (event.key === "Escape") { close(); atlas.sheet = false; return; }
    if (!(event.metaKey || event.ctrlKey)) return;
    if (event.key.toLowerCase() === "b") { event.preventDefault(); atlas.toggleNav(); }
    else if (event.key.toLowerCase() === "o") {
      event.preventDefault();
      query = "";
      atlas.quick = true;
    } else if (event.shiftKey && event.key.toLowerCase() === "f") {
      event.preventDefault();
      atlas.drawer = phone.current;
      atlas.collapsed = false;
      await tick();
      nav?.focusSearch();
    }
  }
  onMount(() => {
    void atlas.load().then(() => {
      if (atlas.doc) void atlas.doc.reload();
      else if (!atlas.selected && (atlas.section === "pages" || atlas.section === "boards")) void atlas.go(atlas.section);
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
  {#if phone.current ? atlas.drawer : !atlas.collapsed}
    <aside use:swipeClose={close}><Navigator {atlas} bind:this={nav} /></aside>
  {/if}
  <section class="at-content" inert={phone.current && atlas.drawer}>
    {#if atlas.error || doc?.error}
      <div role="alert" class="at-bar">{atlas.error || doc?.error}
        <button class="st-btn" onclick={() => {atlas.error = ""; if (doc) doc.error = "";}}>{t("Close")}</button>
      </div>
    {/if}
    {#if doc?.theirs}
      <div class="at-bar" role="status">{t("This page changed on disk")}
        <button class="st-btn" onclick={() => doc?.resolve(false)}>{t("Load theirs")}</button>
        <button class="st-btn" onclick={() => doc?.resolve(true)}>{t("Keep mine")}</button>
      </div>
    {/if}
    {#if atlas.section === "roadmap"}<Roadmap {atlas} />
    {:else if atlas.section === "unfinished"}<Unfinished {atlas} />
    {:else if atlas.section === "memory"}<Memory {atlas} />
    {:else if atlas.section === "boards" && atlas.boardReady}
      {#key atlas.selected?.path}
        <KanbanPanel kanban={atlas.kanban} run={atlas.run} onClose={onAgent}
          onNew={() => atlas.createKind = "board"} milestones={atlas.milestones.map(m => m.title)}
          onDelete={() => atlas.selected && void atlas.change(atlas.selected)} />
      {/key}
    {:else if doc}
      {#key doc}
        {#if atlas.selected?.kind === "canvas"}<Canvas {doc} {atlas} />
        {:else}<Page {doc} {atlas} />{/if}
      {/key}
    {:else if atlas.tree && !atlas.selected && !atlas.error}
      <div class="empty">
        {#if !atlas.tree.exists && atlas.space === "project"}
          <p>{t("Atlas keeps this project's notes, specs, plans and boards as files in .atlas/.")}</p>
        {/if}
        <div class="at-row">
          {#if atlas.section !== "boards"}<button class="st-btn st-btn--primary" onclick={() => atlas.createKind = "page"}>{t("New page")}</button>{/if}
          <button class="st-btn" onclick={() => atlas.createKind = "board"}>{t("New board")}</button>
          {#if atlas.section !== "boards"}<button class="st-btn" onclick={() => atlas.createKind = "canvas"}>{t("New canvas")}</button>{/if}
        </div>
      </div>
    {/if}
  </section>

  {#if atlas.createKind}
    <Dialog title={label(atlas.createKind)} onDismiss={dismiss}>
      <form id="atlas-create" onsubmit={create}>
        <input use:focus class="st-input" aria-label={t("Title")} placeholder={t("Title")} required
          maxlength={atlas.createKind === "board" ? 80 : 200} bind:value={title} />
        {#if atlas.error}<p role="alert">{atlas.error}</p>{/if}
      </form>
      {#snippet actions()}
        <button class="st-btn" onclick={dismiss}>{t("Cancel")}</button>
        <button class="st-btn st-btn--primary" form="atlas-create" disabled={busy || !title.trim()}>{t("Create")}</button>
      {/snippet}
    </Dialog>
  {/if}
  {#if atlas.quick}
    <Dialog title={t("Pages")} onDismiss={() => atlas.quick = false}>
      <input class="st-input" use:focus bind:value={query} placeholder={t("Search")} aria-label={t("Search")}
        onkeydown={e => { const first = results[0]; if (e.key === "Enter" && first) void atlas.open(first,first.space); }} />
      {#each results as page}
        <button class="at-item" onclick={() => atlas.open(page,page.space)}>{page.title}<small>{spaceLabel(page.space)} / {page.path}</small></button>
      {/each}
      {#snippet actions()}<button class="st-btn" onclick={() => atlas.quick = false}>{t("Cancel")}</button>{/snippet}
    </Dialog>
  {/if}
</div>

<style>
  aside { flex:none; width:248px; background:var(--surface); border-right:1px solid var(--line); min-height:0; display:flex; flex-direction:column }
  .at-content { min-width:0; min-height:0; flex:1; display:flex; flex-direction:column; position:relative }
  .empty { margin:auto; display:grid; gap:16px; justify-items:center; font-size:15px; color:var(--text-2); padding:24px }
  .scrim { position:absolute; inset:0; background:color-mix(in srgb,var(--sidebar) 68%,transparent); z-index:8 }
  @media(width < 720px) { aside { position:absolute; inset:0 auto 0 0; z-index:9; width:min(320px,88vw) } }
</style>
