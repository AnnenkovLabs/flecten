<script lang="ts">
  import {onMount} from "svelte";
  import type { DocumentBuffer } from "../../lib/atlas/document.svelte";
  import type { AtlasStore } from "../../lib/atlas/store.svelte";
  import { CanvasModel, color, domain, wire } from "../../lib/atlas/canvas.svelte";
  import {api} from "../../lib/atlas/api";
  import {splitPage} from "../../lib/atlas/frontmatter";
  import {resolvePage} from "../../lib/atlas/links";
  import {wikiTarget,wikiToLinks} from "../../lib/atlas/wiki-markdown";
  import {phone} from "../../lib/phone.svelte";
  import {onAgentEvent,openExternal} from "../../lib/desktop";
  import {AtlasChangedSchema} from "../../../../shared/atlas";
  import {t} from "../../lib/i18n.svelte";
  import {matchesShortcutKey} from "../../lib/thread-shortcuts";
  import Icon from "../Icon.svelte";
  import Markdown from "../Markdown.svelte";
  import KindIcon from "./KindIcon.svelte";

  let {atlas,doc}:{atlas:AtlasStore;doc:DocumentBuffer}=$props();
  let host: HTMLDivElement;
  let model=$state<CanvasModel>();
  let excerpts=$state<Record<string,string>>({});
  function focus(el:HTMLElement){el.focus();}
  function finish(){
    if(model){model.editing="";model.save();}
  }
  onMount(()=>{
    model=new CanvasModel(doc,host,(node,event)=>{
      if(node.type==="text")followLink(event);
      if(node.type==="file")atlas.link(node.file);
      if(node.type==="link" && URL.canParse(node.url) && ["https:","http:"].includes(new URL(node.url).protocol))void openExternal(node.url).catch(atlas.fail);
    });
    // A trackpad pinch arrives as a wheel with Ctrl; two fingers and the plain wheel move the view.
    function wheel(event:WheelEvent){
      event.preventDefault();
      if(!model)return;
      if(event.ctrlKey||event.metaKey){
        model.scale(Math.exp(-Math.max(-25,Math.min(25,event.deltaY))*.008),model.local(event));
        return;
      }
      const sideways=event.shiftKey&&!event.deltaX;
      model.x-=sideways?event.deltaY:event.deltaX;
      model.y-=sideways?0:event.deltaY;
    }
    host.addEventListener("wheel",wheel,{passive:false});
    // Fitted once, when the canvas first has a size: later the view belongs to the person.
    let sized=host.clientWidth>0;
    const resize = new ResizeObserver(()=>{
      if(sized||!host.clientWidth)return;
      sized=true;
      model?.fit();
    });
    resize.observe(host);
    // A program that edits a page need not touch its `updated`, so what changed is read again.
    const unwatch=onAgentEvent(event=>{
      if(event.type!=="atlas.changed")return;
      const {space,paths}=AtlasChangedSchema.parse(event);
      for(const file of read.keys()){
        const page=resolvePage(atlas.pages,file);
        if(page?.space===space && (!paths.length||paths.includes(page.path)))read.delete(file);
      }
    });
    return ()=>{unwatch();resize.disconnect();host.removeEventListener("wheel",wheel);};
  });
  $effect(()=>model?.load(doc.text));
  // What each card was last read as: a new tree rereads only cards whose page changed.
  const read=new Map<string,string>();
  $effect(()=>{
    const files=model?.data.nodes.filter(n=>n.type==="file") ?? [];
    for(const node of files){
      const page=resolvePage(atlas.pages,node.file);
      if(!page)continue;
      const stamp=JSON.stringify([page.space,page.path,page.updated]);
      if(read.get(node.file)===stamp)continue;
      read.set(node.file,stamp);
      void api("atlas.read",{space:page.space,path:page.path}).then(d=>excerpts[node.file]=splitPage(d.text).body.slice(0,350))
        .catch(error=>{read.delete(node.file);atlas.fail(error);});
    }
  });
  function addNote(){
    model?.add({x:host.clientWidth/2-125*model.zoom,y:host.clientHeight/2-69*model.zoom});
  }
  function keydown(event:KeyboardEvent){
    // A field keeps its own keys, among them its own undo.
    const typing=event.target instanceof HTMLInputElement||event.target instanceof HTMLTextAreaElement;
    if(!typing&&(event.ctrlKey||event.metaKey)&&!event.altKey){
      const z=matchesShortcutKey(event,"z","KeyZ");
      const redo=z?event.shiftKey:matchesShortcutKey(event,"y","KeyY");
      if(z||redo){event.preventDefault();model?.step(redo);return;}
    }
    // The delete key of a Mac sends Backspace.
    if(event.key==="Delete"||event.key==="Backspace")model?.remove();
    if(event.key==="Escape")host.focus();
    // Only from the canvas itself: Enter on a button or in a field keeps its own meaning.
    if(event.key!=="Enter"||event.target!==host||phone.current||!model||model.selected.length!==1)return;
    const node=model.data.nodes.find(n=>n.id===model?.selected[0]);
    if(node?.type!=="text")return;
    event.preventDefault();
    model.editing=node.id;
  }
  function followLink(event:PointerEvent){
    const href=document.elementFromPoint(event.clientX,event.clientY)?.closest("a")?.getAttribute("href")??"";
    const page=wikiTarget(href);
    if(page)atlas.link(page);
    else if(URL.canParse(href) && ["https:","http:"].includes(new URL(href).protocol))void openExternal(href).catch(atlas.fail);
  }
  function double(event:MouseEvent) {
    if(phone.current||!model||!(event.target instanceof Element))return;
    const target = document.elementFromPoint(event.clientX,event.clientY) ?? event.target;
    const node=target.closest<HTMLElement>("[data-node]")?.dataset.node;
    const edge=target.closest<SVGElement>("[data-edge]")?.dataset.edge;
    if(edge)model.editing=edge;
    else if(node){if(model.data.nodes.find(n=>n.id===node)?.type==="text")model.editing=node;}
    else if(!target.closest("button,input,textarea"))model.add(model.local(event));
  }
</script>
<!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions (A canvas application owns keyboard selection and pointer gestures.) -->
<div class="canvas" role="application" aria-label={t("Canvas")} tabindex="0" bind:this={host}
  onpointerdown={e=>model?.start(e)} onpointermove={e=>model?.move(e)}
  onpointerup={e=>model?.end(e)} onpointercancel={e=>model?.end(e)}
  ondblclick={double} onkeydown={keydown}
  ondragover={e=>e.preventDefault()} ondrop={e=>{e.preventDefault();const path=e.dataTransfer?.getData("application/x-atlas-page");if(path)model?.add(model.local(e),path);}}>
  {#if model}
    {@const board=model}
    <div class="plane" style:transform={"translate("+board.x+"px,"+board.y+"px) scale("+board.zoom+")"}>
      <svg aria-hidden="true">
        <defs><marker id="at-arrow" markerWidth="8" markerHeight="8" refX="7" refY="4" orient="auto-start-reverse"><path d="M0 0 L8 4 L0 8Z" fill="context-stroke"/></marker></defs>
        {#each board.data.edges as edge (edge.id)}
          {@const path=board.path(edge)}
          {#if path}
            <path d={path.d} fill="none" stroke={edge.color?color(edge.color):"var(--muted)"} stroke-width={board.selected.includes(edge.id)?3:1.5}
              marker-start={edge.fromEnd==="arrow"?"url(#at-arrow)":undefined} marker-end={edge.toEnd!=="none"?"url(#at-arrow)":undefined}/>
            <path data-edge={edge.id} d={path.d} fill="none" stroke="transparent" stroke-width="16"/>
          {/if}
        {/each}
        {#if board.pending}<path d={wire(board.pending.a,board.pending.b).d} stroke="var(--primary)" fill="none"/>{/if}
      </svg>
      {#each board.data.edges as edge (edge.id)}
        {@const path=board.path(edge)}
        {#if path && (edge.label || board.editing===edge.id)}
          <div class="edge" data-edge={edge.id} style:left={path.x+"px"} style:top={path.y+"px"}>
            {#if board.editing===edge.id}
              <input use:focus aria-label={t("Label")} bind:value={edge.label} oninput={e=>{edge.label=e.currentTarget.value;board.save();}} onblur={finish} onkeydown={e=>{if(e.key==="Enter"&&!e.isComposing)host.focus();}} />
            {:else}{edge.label}{/if}
          </div>
        {/if}
      {/each}
      {#each board.data.nodes as node (node.id)}
        <div class="node" class:group={node.type==="group"} data-node={node.id}
          class:selected={!phone.current && board.selected.includes(node.id)}
          style:left={node.x+"px"} style:top={node.y+"px"} style:width={node.width+"px"} style:height={node.height+"px"}
          style:border-color={color(node.color)}>
          {#if node.type==="group"}<strong>{node.label}</strong>
          {:else if node.type==="file"}
            {@const page=resolvePage(atlas.pages,node.file)}
            <strong class="file">{#if page}<KindIcon entry={page}/>{/if}{page?.title??node.file}</strong>
            <div class="excerpt"><Markdown text={wikiToLinks(excerpts[node.file]??"")}/></div>
          {:else if node.type==="link"}<strong>{domain(node.url)}</strong>
          {:else if board.editing===node.id}
            <textarea use:focus aria-label={t("Text")} bind:value={node.text} oninput={e=>{node.text=e.currentTarget.value; board.save();}} onblur={finish}></textarea>
          {:else}<div class="markdown"><Markdown text={wikiToLinks(node.text)}/></div>{/if}
          {#if !phone.current}
            <span data-connect></span><span data-size></span>
          {/if}
        </div>
      {/each}
    </div>
    <div class="tools at-row">
      {#if !phone.current}<button class="st-btn" onclick={addNote}><Icon name="plus" size={15}/>{t("Add note")}</button>{/if}
      <button class="st-btn zoom" aria-label={t("Zoom to 100%")} data-tooltip={t("Zoom to 100%")}
        onclick={()=>board.scale(1/board.zoom,{x:host.clientWidth/2,y:host.clientHeight/2})}>{Math.round(board.zoom*100)}%</button><button class="st-btn" onclick={()=>board.fit()}>{t("Fit")}</button>
    </div>
  {/if}
</div>
<style>
  .canvas {position:relative;flex:1;overflow:hidden;touch-action:none;user-select:none;cursor:grab;outline:none}
  .plane {position:absolute;transform-origin:0 0}
  svg {position:absolute;overflow:visible;width:1px;height:1px}
  [data-edge]{cursor:pointer}
  .edge {position:absolute;white-space:nowrap;transform:translate(-50%,-50%);padding:3px 8px;border-radius:calc(5px * var(--round));background:var(--bg);font-size:12px}
  .node {position:absolute;cursor:move;padding:14px;border:1.5px solid;border-radius:calc(12px * var(--round));background:var(--surface);overflow-wrap:anywhere}
  .node.group {z-index:-1;background:color-mix(in srgb,var(--raised) 35%,transparent)}
  .node.selected {outline:2px solid var(--primary);outline-offset:3px}
  strong {font-size:16px;font-weight:600;color:var(--text);display:block;overflow:hidden;white-space:nowrap;text-overflow:ellipsis}
  .file {display:flex;align-items:center;gap:6px}
  .excerpt {color:var(--text-2);height:calc(100% - 32px);overflow:hidden;margin:8px 0}
  .node :global(.markdown a) {color:var(--primary);text-decoration:none;cursor:pointer}
  .excerpt :global(.markdown) {color:var(--text-2)}
  .markdown,textarea {width:100%;height:100%;overflow:auto}
  textarea,input {background:var(--bg);color:var(--text);font:inherit;border:none;resize:none;user-select:text}
  [data-connect],[data-size]{position:absolute;right:-6px;width:12px;height:12px;opacity:0;background:var(--primary)}
  [data-connect]{top:50%;border-radius:50%;cursor:crosshair}
  [data-size]{bottom:-4px;border-radius:3px;cursor:nwse-resize}
  .node:is(:hover,.selected) span {opacity:1}
  .tools {position:absolute;bottom:16px;right:16px;background:var(--raised);padding:4px;border-radius:calc(10px * var(--round));font-size:13px}
  .zoom {min-width:56px;font-variant-numeric:tabular-nums}
</style>
