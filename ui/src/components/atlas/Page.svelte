<script lang="ts">
  import type { DocumentBuffer } from "../../lib/atlas/document.svelte";
  import type { AtlasStore } from "../../lib/atlas/store.svelte";
  import {useLines} from "../../lib/lines/store.svelte";
  const lines=useLines();
  import { t } from "../../lib/i18n.svelte";
  import { relativeTime } from "../../lib/ui-polish";
  import { phone } from "../../lib/phone.svelte";
  import { label } from "../../lib/atlas/labels";
  import { proposalDiff } from "../../lib/atlas/diff";
  import { splitPage } from "../../lib/atlas/frontmatter";
  import DiffFile from "../DiffFile.svelte";
  import Icon from "../Icon.svelte";
  import MarkdownEditor from "./MarkdownEditor.svelte";
  import Inspector from "./Inspector.svelte";

  let { doc, atlas }: { doc:DocumentBuffer;atlas:AtlasStore } = $props();
  let selection = $state("");
  const open = $derived(phone.current ? atlas.sheet : atlas.inspector);
  const meta = $derived(doc.meta);
  const root = $derived(atlas.tree?.root ?? "");
  const author = $derived(meta.author === "agent");
  const proposal = $derived(doc.review ?? doc.proposals[0]);
  function close() { doc.review = undefined; doc.draft = undefined; }
</script>

<div class="layout">
  <div class="at-scroll paper">
    <article>
      <div class="heading">
        <input aria-label={t("Title")} maxlength="200" value={meta.title} readonly={!!doc.review}
          onchange={e=>{const name=e.currentTarget.value.trim();if(name)doc.field("title",name);else e.currentTarget.value=meta.title;}}
          onkeydown={e=>{if(e.key==="Enter")e.currentTarget.blur();}}/>
        <button class="at-icon" aria-label={t("Properties")} data-tooltip={t("Properties")} aria-expanded={open} onclick={()=>atlas.toggleInspector()}>
          <Icon name={open?"panel-right-close":"panel-right-open"} />
        </button>
      </div>
      <div class="at-row at-meta">
        {label(meta.type)} · {#if author}<Icon name="brain" size={14}/>{t("Agent")}{:else}{t("You")}{/if}
        {#if meta.updated} · {t("Edited {0}",[relativeTime(meta.updated)])}{/if}
        {#if doc.disk.outdated.length}
          <span class="at-pill">{t("Outdated")}</span>
          <button class="st-btn" onclick={()=>atlas.chat.begin(doc,root)}>{t("Update from code")}</button>
        {/if}
      </div>
      {#if proposal}
        <div class="suggestion">
          <div><strong>{t("An agent suggests changes to this page")}</strong>
            <div class="at-meta">{proposal.summary}</div>
          </div>
          <div class="at-row">
            {#if doc.review}
              <button class="st-btn st-btn--primary" onclick={()=>doc.decide(true)}>{doc.draft===undefined?t("Accept"):t("Save")}</button>
              {#if doc.draft===undefined}<button class="st-btn" onclick={()=>doc.draft=proposal.text}>{t("Edit before accepting")}</button>{/if}
              <button class="st-btn" onclick={()=>doc.decide(false)}>{t("Reject")}</button>
              <button class="at-icon" aria-label={t("Close")} onclick={close}><Icon name="x" size={15}/></button>
            {:else}
              <button class="st-btn" onclick={()=>doc.review=proposal}>{t("Review")}</button>
            {/if}
          </div>
        </div>
      {/if}
      {#if doc.review && doc.draft===undefined}
        <div class="review"><DiffFile file={proposalDiff(doc.review)} /></div>
      {:else if doc.draft!==undefined}
        <MarkdownEditor {atlas} text={splitPage(doc.draft).body} change={body=>doc.draft=splitPage(doc.draft??"").header+body} select={()=>{}} />
      {:else}
        <MarkdownEditor {atlas} text={doc.page.body} change={body=>doc.edit(doc.page.header+body)} select={text=>selection=text}/>
      {/if}
    </article>
    {#if selection && !doc.review}
      <div class="toolbar"><button class="st-btn" onmousedown={e=>e.preventDefault()} onclick={()=>atlas.chat.begin(doc,root,selection)}><Icon name="brain" size={16}/>{t("Ask agent")}</button>
        {#if lines?.list.length}<button class="st-btn" onmousedown={e=>e.preventDefault()} onclick={e=>lines.share={anchor:e.currentTarget,context:{kind:"page",path:doc.location.path,title:meta.title,text:selection}}}>{t("Send to line")}</button>{/if}
      </div>
    {/if}
  </div>
  {#if open}
    {#if phone.current}<button class="shade" aria-label={t("Close")} onclick={()=>atlas.sheet=false}></button>{/if}
    <Inspector {atlas} {doc} />
  {/if}
</div>
<style>
  .layout {display:flex;flex:1;min-height:0}
  .paper {position:relative;min-width:0}
  article {margin:0 auto;width:min(100%,calc(72ch + 80px));padding:36px 40px 0;font-size:16px}
  .heading {display:flex;align-items:center;gap:12px}
  input {font:600 30px/1.25 var(--font);color:var(--text);width:100%;min-width:0;background:none;border:none;text-overflow:ellipsis;padding:0}
  .heading + div {margin:8px 0 28px;font-size:13px}
  .suggestion {display:flex;align-items:center;justify-content:space-between;flex-wrap:wrap;gap:12px;padding:12px 14px;border-left:2px solid var(--primary);background:var(--surface);margin-bottom:24px;font-size:13px;overflow-wrap:anywhere}
  .suggestion .at-meta {margin-top:4px}
  .toolbar {position:sticky;bottom:12px;margin:0 auto;width:fit-content;z-index:4}
  .toolbar button {background:var(--raised-hover);color:var(--primary)}
  .shade {position:absolute;inset:0;z-index:5;background:color-mix(in srgb,var(--panel) 55%,transparent)}
  @media(width < 1260px){article {padding:26px 24px 0}}
  @media(height < 700px) and (width >= 720px){article {padding-top:18px}.heading + div {margin:4px 0 16px}}
  @media(width < 720px){
    article {padding:20px 16px 0} input{font-size:25px}.heading + div{margin:4px 0 20px}
    .suggestion .at-row {flex:1 0 100%;flex-wrap:nowrap;gap:6px}
    .suggestion .st-btn {flex:0 1 auto;min-width:0;padding-inline:10px;line-height:1.25}
    .suggestion .at-icon {flex:none;margin-left:auto}
    .review :global(.hunk-lines),.review :global(.dl) {width:auto}
    .review :global(.dl) {grid-template-columns:34px 34px 16px minmax(0,1fr)}
    .review :global(.lt) {white-space:pre-wrap;overflow-wrap:anywhere}
  }
</style>
