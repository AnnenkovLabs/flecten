<script lang="ts">
  import { onMount } from "svelte";
  import { editor } from "../../lib/atlas/editor";
  import type { AtlasStore } from "../../lib/atlas/store.svelte";

  let {atlas,text,change,select}:{
    atlas:AtlasStore; text:string; change:(text:string)=>void; select:(value:string)=>void;
  } = $props();
  let host: HTMLDivElement;
  let instance: ReturnType<typeof editor> | undefined;
  onMount(()=>{
    const file = (atlas.space==="project"?".atlas/":atlas.tree?.root+"/") + atlas.selected?.path;
    instance = editor(host,{file,text,pages:()=>atlas.pages,open:target=>atlas.link(target),change,select});
    return ()=>instance?.destroy();
  });
  $effect(()=>{const value=text; instance?.sync(value);});
</script>
<div class="editor" bind:this={host}></div>

<style>
  .editor {font:400 16px/1.65 var(--font);color:var(--text-body);min-height:260px}
  .editor :global(.cm-editor.cm-focused){outline:none}
  .editor :global(.cm-scroller){font:inherit;line-height:inherit;overflow:visible}
  .editor :global(.cm-content){caret-color:var(--primary);padding:0 0 96px;min-height:240px}
  .editor :global(.cm-line){padding:0}
  .editor :global(.at-h1),.editor :global(.at-h2),.editor :global(.at-h3){color:var(--text);font-weight:600;line-height:1.4;padding:4px 0 8px}
  .editor :global(.at-h1){font-size:25px}
  .editor :global(.at-h2){font-size:21px}
  .editor :global(.at-h3){font-size:18px}
  .editor :global(.at-strong){font-weight:700;color:var(--text)}
  .editor :global(.at-italic){font-style:italic}
  .editor :global(.at-strike){text-decoration:line-through}
  .editor :global(.at-quote){border-left:3px solid var(--line-strong);padding-left:16px;color:var(--text-2)}
  .editor :global(.at-list){padding-left:24px;text-indent:-24px}
  .editor :global(.at-rule){border-bottom:1px solid var(--line-strong)}
  .editor :global(input[type=checkbox]){accent-color:var(--primary);width:15px;height:15px;margin:0 9px 0 0;vertical-align:-1px;cursor:pointer}
  .editor :global(.at-inline),.editor :global(.at-fence),.editor :global(.at-table){font:14px/1.65 var(--mono);background:var(--surface)}
  .editor :global(.at-inline){border-radius:5px;padding:2px 4px;color:var(--text)}
  .editor :global(.at-fence){padding-inline:14px}
  .editor :global(.at-table){white-space:pre;background:none}
  .editor :global(.at-language){color:var(--muted);font-size:12px}
  .editor :global(.at-link),.editor :global(.at-missing){color:var(--primary);cursor:pointer}
  .editor :global(.at-missing){color:var(--muted);text-decoration:underline dotted}
  .editor :global(.at-media){text-align:center;padding:16px 0}
  .editor :global(.at-diagram){cursor:pointer}
  .editor :global(.at-diagram pre){text-align:start;white-space:pre-wrap;font:14px/1.65 var(--mono);margin:8px 0 0}
  .editor :global(.at-media img),.editor :global(.at-media svg){max-width:100%;height:auto}
  @media(height < 700px) and (width >= 720px) {
    .editor :global(.cm-scroller){line-height:1.55}
    .editor :global(.at-fence){line-height:1.4}
    .editor :global(.at-media){padding-block:8px}
  }
  .editor :global(.cm-tooltip.cm-tooltip-autocomplete){background:var(--raised);border:1px solid var(--line-strong);border-radius:9px;overflow:hidden;max-width:min(440px,88vw);color:var(--text);font:14px var(--font);padding:4px}
  .editor :global(.cm-tooltip-autocomplete ul){font:inherit}
  .editor :global(.cm-tooltip-autocomplete li[role=option]){padding:8px;border-radius:6px}
  .editor :global(.cm-tooltip-autocomplete li[aria-selected=true]){background:var(--raised-hover);color:var(--primary)}
  .editor :global(.cm-completionDetail){font:12px var(--font);color:var(--muted)}
</style>
