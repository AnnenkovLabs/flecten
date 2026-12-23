<script lang="ts">
  import { findMentionTrigger } from "../../lib/composer/mention-query";
  import { mentionSpans } from "../../lib/lines/role";
  import { t } from "../../lib/i18n.svelte";
  import MentionMenu from "../composer/MentionMenu.svelte";
  import PromptEditor from "../composer/PromptEditor.svelte";

  let {value=$bindable(),projects,onProject}:{value:string;projects:{path:string;name:string}[];onProject:(path:string)=>void}=$props();
  const limit=2000;
  let editor=$state<PromptEditor>();
  let query=$state<string>();
  let start=0;
  const mentions=$derived(mentionSpans(value,projects));
  const items=$derived(projects.map(({path,name})=>({path,label:name,kind:"folder" as const})));
  function track() {
    const before=editor?.before()??"";
    const match=editor && findMentionTrigger(before,before.length,[]);
    if(match) start=match.start;
    query=match?.query;
  }
  function newline(event:KeyboardEvent) {
    if(event.key!=="Enter" || event.shiftKey || event.isComposing) return;
    event.preventDefault();
    editor?.insertNewline();
  }
</script>
<div class="role composer">
  <PromptEditor id="line-role" label={t("What is it for?")} bind:this={editor} bind:value bind:mentions={()=>mentions,()=>{}}
    placeholder={t("For example: watch the release branch of flecten and keep the changelog.")}
    menu={query===undefined?undefined:"mention"} oninput={track} onselection={track} onkeydown={newline}
    onpaste={()=>{}} ondragover={()=>{}} ondragleave={()=>{}} ondrop={()=>{}}/>
  {#if query!==undefined && items.length}
    <MentionMenu id="line-role-projects" {items} {query} limit={6} onClose={()=>query=undefined}
      onSelect={item=>{editor?.insertMention(start,item);onProject(item.path);query=undefined}}/>
  {/if}
</div>
<span class="st-hint" class:over={value.length>limit}>
  {value.length>limit*0.8?`${value.length} / ${limit}`:t("Type @ to point at a project. You can also tell it in the chat.")}
</span>
<style>
  .role {position:relative;padding:10px 12px 4px;border-radius:calc(12px * var(--round));background:var(--panel);box-shadow:inset 0 0 0 1px var(--line-strong);transition:box-shadow var(--t-touch) var(--ease)}
  .role:focus-within {box-shadow:inset 0 0 0 1px var(--primary)}
  .role :global(.prompt-editor) {min-height:64px;padding:0 0 6px;font-size:13.5px}
  .over {color:var(--error)}
</style>
