<script lang="ts">
  import { SvelteSet } from "svelte/reactivity";
  import type { AtlasEntry, AtlasSearchHit } from "../../../../shared/atlas";
  import { api } from "../../lib/atlas/api";
  import { kinds, type AtlasStore, type Section } from "../../lib/atlas/store.svelte";
  import { label, spaceLabel } from "../../lib/atlas/labels";
  import {useLines} from "../../lib/lines/store.svelte";
  const lines=useLines();
  async function sendPage(){
    if(!context)return;
    const {entry,anchor}=context;
    context=undefined;
    const path=entry.path;
    try{
      const text=atlas.doc?.location.path===path?atlas.doc.text:(await api("atlas.read",{space:atlas.space,path})).text;
      lines.share={anchor,context:{kind:"page",text,path,title:entry.title}};
    }catch(error){atlas.fail(error)}
  }
  import { t } from "../../lib/i18n.svelte";
  import { phone } from "../../lib/phone.svelte";
  import Icon from "../Icon.svelte";
  import FloatingMenu from "../FloatingMenu.svelte";

  let { atlas }: {atlas:AtlasStore} = $props();
  const folded = new SvelteSet<string>();
  const expanded = new SvelteSet<string>();
  let query = $state("");
  let hits = $state<AtlasSearchHit[]>([]);
  let input: HTMLInputElement;
  let trigger = $state<HTMLButtonElement | null>(null);
  let menu = $state(false);
  let context = $state<{entry: AtlasEntry; anchor:HTMLElement; point?:{x:number;y:number}}>();
  let edit = $state<{entry:AtlasEntry;kind:"rename"|"move"|"delete";value:string}>();
  // Unfinished work and memory belong to this computer, not to the server.
  const sections = $derived(atlas.space==="server" ? ["roadmap"] as const : ["roadmap","unfinished","memory"] as const);
  const parent = (path:string) => path.slice(0,Math.max(0,path.lastIndexOf("/")));
  const name = (path:string) => path.slice(path.lastIndexOf("/")+1);
  const children = (path:string) => atlas.entries.filter(e => e.kind !== "board" && e.path !== "boards" && parent(e.path) === path);
  const toggle = (path:string) => folded.has(path) ? folded.delete(path) : folded.add(path);
  const search = $derived(query.trim());
  export function focusSearch() { input.focus(); input.select(); }

  $effect(() => {
    const space = atlas.space;
    const query = search;
    hits = [];
    if (!query) return;
    let active = true;
    void api("atlas.search",{space,query}).then(data => { if (active) hits = data.hits; }).catch(atlas.fail);
    return () => {active = false;};
  });
  function openHit(hit:AtlasSearchHit) {
    const entry = atlas.entries.find(e=>e.path === hit.path);
    if (entry) void atlas.open(entry);
    query = "";
  }
  function go(section:Section) {
    query = "";
    void atlas.go(section);
  }
  function action(kind:"rename"|"move"|"delete") {
    if (!context) return;
    const {entry} = context;
    context = undefined;
    edit = {kind,entry,value:kind === "rename" ? name(entry.path) : parent(entry.path)};
  }
  function apply() {
    if (!edit) return;
    const {kind,entry,value} = edit;
    edit = undefined;
    if (kind === "delete") void atlas.change(entry);
    else {
      const dir = kind === "rename" ? parent(entry.path) : value.trim();
      const file = kind === "rename" ? value.trim() : name(entry.path);
      if (file) void atlas.change(entry,dir ? dir + "/" + file : file);
    }
  }
  function drop(event:DragEvent,folder:string) {
    event.preventDefault();
    const path = event.dataTransfer?.getData("application/x-atlas-page");
    const entry = atlas.entries.find(e=>e.path === path);
    if (entry) void atlas.change(entry,folder+"/"+name(entry.path));
  }
  function select(node:HTMLInputElement){node.focus();node.select();}
</script>

{#snippet row(entry:AtlasEntry,depth:number)}
  {@const folder = entry.kind === "folder"}
  <div class="entry" class:active={entry.path === atlas.selected?.path}>
    <button class="at-item" class:active={entry.path === atlas.selected?.path} style:padding-left={8+depth*14+"px"}
      draggable={entry.kind === "page"} ondragstart={e=>e.dataTransfer?.setData("application/x-atlas-page",entry.path)}
      ondragover={e=>{if(folder)e.preventDefault();}} ondrop={e=>{if(folder)drop(e,entry.path);}}
      oncontextmenu={e=>{e.preventDefault();context={entry,anchor:e.currentTarget,point:{x:e.clientX,y:e.clientY}};}}
      onclick={() => folder ? (expanded.has(entry.path) ? expanded.delete(entry.path) : expanded.add(entry.path)) : atlas.open(entry)} data-tooltip={entry.path}>
      <Icon size={15} name={folder ? expanded.has(entry.path) ? "folder-open":"folder" : entry.kind === "board" ? "kanban":entry.kind === "canvas" ? "layers":entry.type==="milestone"?"star":"file"} />
      <span>{entry.title}</span>
    </button>
    <button class="at-icon options" aria-label={t("Actions")} onclick={e=>context={entry,anchor:e.currentTarget}}><Icon name="more" size={15}/></button>
  </div>
  {#if edit?.entry.path === entry.path}
    <form class="at-row" onsubmit={e=>{e.preventDefault(); apply();}}>
      {#if edit.kind === "delete"}<span>{t("Delete “{0}”?",[entry.title])}</span>
      {:else}<input class="st-input" use:select bind:value={edit.value} aria-label={edit.kind==="rename"?t("Rename"):t("Move to")} />{/if}
      <button type="button" class="st-btn" onclick={()=>edit=undefined}>{t("Cancel")}</button>
      <button class="st-btn">{edit.kind==="delete"?t("Delete"):t("Save")}</button>
    </form>
  {/if}
  {#if folder && expanded.has(entry.path)}
    {#each children(entry.path) as child (child.path)}{@render row(child,depth+1)}{/each}
  {/if}
{/snippet}

<div class="head">
  {#if !phone.current}<h2><Icon name="book" size={19}/>{t("Atlas")}</h2>{/if}
  <div class="spaces">
    {#each atlas.spaces as space}
      <button aria-pressed={atlas.space===space} onclick={()=>{query="";void atlas.go("pages",space);}}>{#if space==="server"}<Icon name="server" size={13}/>{/if}{spaceLabel(space)}</button>
    {/each}
  </div>
  <div class="tools">
    <label><Icon name="search" size={15}/><input type="search" bind:this={input} placeholder={t("Search")} aria-label={t("Search")} bind:value={query}
      onkeydown={e=>{if(e.key==="Enter"&&hits[0])openHit(hits[0]);}} /></label>
    <button class="st-btn" aria-haspopup="menu" bind:this={trigger} onclick={()=>menu=!menu}><Icon name="plus" size={14}/>{t("New")}</button>
  </div>
</div>
<nav class="at-scroll" aria-label={t("Atlas")}>
  {#if search}
    {#each hits as hit}
      <button class="at-item hit" onclick={()=>openHit(hit)}>{hit.title}<span class="at-meta">{hit.excerpt || hit.path}</span></button>
    {:else}<p class="at-meta">{t("No results")}</p>{/each}
  {:else}
    {#each ["pages","boards"] as section}
      <button class="at-item section" onclick={()=>toggle(section+"/")} aria-expanded={!folded.has(section+"/")}>
        <Icon name={folded.has(section+"/")?"chevron-right":"chevron-down"} size={14}/>{section==="pages"?t("Pages"):t("Boards")}
      </button>
      {#if !folded.has(section+"/")}
        {#each section==="pages"?children(""):atlas.boards as entry (entry.path)}
          {@render row(entry,0)}
        {:else}{#if section==="boards"}
          <button class="at-item" onclick={()=>atlas.createKind="board"}><Icon name="plus" size={15}/>{t("New board")}</button>{/if}
        {/each}
      {/if}
    {/each}
    <div class="links">
      {#each sections as section}
        <button class="at-item" class:active={atlas.section===section} onclick={()=>go(section)}>
          <Icon size={16} name={section==="roadmap"?"compass":section==="unfinished"?"hourglass":"brain"}/>{label(section)}
        </button>
      {/each}
    </div>
  {/if}
</nav>
{#if menu}
  <FloatingMenu anchor={trigger} menuOpener={trigger} label={t("New")} role="menu" preferred="below" width={190} onClose={()=>menu=false}>
    {#each kinds as kind}
      <button class="at-item" role="menuitem" tabindex="-1" onclick={()=>{menu=false;atlas.createKind=kind;}}>{label(kind)}</button>
    {/each}
  </FloatingMenu>
{/if}
{#if context}
  <FloatingMenu anchor={context.anchor} point={context.point} role="menu" label={t("Actions")} width={185} onClose={()=>context=undefined}>
    {#if context.entry.kind==="page" && lines?.list.length}<button class="at-item" role="menuitem" tabindex="-1" onclick={sendPage}>{t("Send to line")}</button>{/if}
    <button class="at-item" role="menuitem" tabindex="-1" onclick={()=>action("rename")}>{t("Rename")}</button>
    <button class="at-item" role="menuitem" tabindex="-1" onclick={()=>action("move")}>{t("Move to")}</button>
    <button class="at-item" role="menuitem" tabindex="-1" onclick={()=>action("delete")}>{t("Delete")}</button>
  </FloatingMenu>
{/if}

<style>
  .head {display:grid; gap:12px; padding:18px 14px 6px}
  h2,.tools,label {display:flex;align-items:center;gap:8px}
  h2 {margin:0 0 4px;color:var(--primary);font-size:17px;font-weight:600}
  .spaces {display:flex;background:var(--panel);padding:3px;border-radius:9px}
  .spaces button {flex:1;display:inline-flex;align-items:center;justify-content:center;gap:6px;min-height:30px;border-radius:6px;color:var(--muted);font-size:13px;font-weight:500}
  .spaces [aria-pressed=true]{color:var(--text);background:var(--raised-hover)}
  label {padding:0 8px;min-width:0;flex:1;border:1px solid var(--line-strong);border-radius:7px;color:var(--muted)}
  input[type=search]{width:100%;min-width:0;height:32px;background:none;border:none;color:var(--text);font-size:13px}
  nav {padding:0 10px 16px;color:var(--text-2)}
  .entry {position:relative}
  .entry .at-item {padding-right:32px}
  .entry span,.hit span {white-space:nowrap;overflow:hidden;text-overflow:ellipsis}
  .options {position:absolute;top:0;right:0}
  .hit {align-items:flex-start;flex-direction:column;gap:2px}
  .hit span {max-width:100%}
  .section {font-weight:600;margin-top:12px;color:var(--text)}
  .links {margin-top:16px;border-top:1px solid var(--line);padding-top:12px}
  form {padding:8px;font-size:13px;overflow-wrap:anywhere}
  @media(height < 700px) and (width >= 720px){
    .head {padding-block:10px 4px;gap:6px}
    .head h2 {font-size:15px;margin:0}
    nav .at-item {min-height:30px;padding-block:4px}
    .section {margin-top:6px}
    .links {margin-top:6px;padding-top:6px}
  }
  @media(hover:hover){.entry:not(:hover,:focus-within) .options {opacity:0}}
  @media(width < 720px){.spaces button,input[type=search]{min-height:44px}.entry .at-item {padding-right:44px}}
</style>
