<script lang="ts">
  import { linesSessionId } from "../../../../shared/lines";
  import { parseRecommendedLabel } from "../../../../shared/question";
  import { t } from "../../lib/i18n.svelte";
  import { closeNote,type InboxResponse,type Snapshot } from "../../lib/lines/api";
  import { useLines } from "../../lib/lines/store.svelte";
  import {buildQuestionAnswers,canSubmitQuestionDraft,type QuestionDraft,toggleQuestionOption} from "../../lib/run/question-draft";
  import { relativeTime } from "../../lib/ui-polish";

  let {item}:{item:Snapshot["inbox"][number]}=$props();
  const lines=useLines();
  let draft=$state<QuestionDraft>({selected:{},custom:{}});
  let reason=$state("");
  let pending=$state(false);
  const questions=$derived(item.questions??[]);
  async function respond(response:InboxResponse){
    pending=true;
    if(!await lines.send({type:"lines.inbox.respond",itemId:item.id,response}))pending=false;
  }
  function open(){
    if(item.project && item.sessionId){
      lines.inbox=false;
      void lines.navigate(item.project,item.sessionId);
    }else void lines.open(linesSessionId(item.lineId),item.kind==="thread"?item.requestId:"");
  }
</script>

<div class="ln-item ln-stack">
  <div class="ln-copy">
    <div class="ln-row ln-between">
      <strong class="ln-label">{item.kind==="approval" && item.title==="github"?t("A change on GitHub"):item.title}</strong>
      <time class="ln-meta" datetime={item.at}>{relativeTime(item.at)}</time>
    </div>
    {#if item.project}<span class="ln-meta">{item.project}</span>{/if}
    {#if !questions.length}<span>{item.detail}</span>{/if}
  </div>
  {#each questions as q (q.id)}
    <div class="ln-copy">
      <span>{q.question}</span>
      <div class="ln-row">
        {#each q.options as option}
          {@const selected=draft.selected[q.id]?.includes(option.label)??false}
          <button class="st-chip" class:is-on={selected} aria-pressed={selected} disabled={pending}
            onclick={()=>draft=toggleQuestionOption(draft,q,option.label)}>{parseRecommendedLabel(option.label).text}</button>
        {/each}
        {#if q.allowCustom!==false || !q.options.length}
          <input class="st-input" aria-label={q.question} bind:value={draft.custom[q.id]}/>
        {/if}
      </div>
    </div>
  {/each}
  <div class="ln-row">
    {#if item.kind==="approval"}
      <button class="st-btn st-btn--primary" disabled={pending} onclick={()=>respond({approval:"allow_once"})}>{t("Allow")}</button>
      <button class="st-btn" disabled={pending} onclick={()=>respond({approval:"deny"})}>{t("Deny")}</button>
    {:else if item.kind==="thread"}
      <input class="st-input" aria-label={t("Reason")} placeholder={t("Reason")} bind:value={reason}/>
      <button class="st-btn" disabled={pending} onclick={()=>respond({thread:"done",reason:reason.trim()||closeNote.done})}>{t("Done")}</button>
      <button class="st-btn" disabled={pending} onclick={()=>respond({thread:"cancelled",reason:reason.trim()||closeNote.cancelled})}>{t("Drop")}</button>
    {:else}
      <button class="st-btn st-btn--primary" disabled={pending || !canSubmitQuestionDraft(draft,questions)}
        onclick={()=>respond({answers:buildQuestionAnswers(draft,questions)})}>{t("Send")}</button>
    {/if}
    <button class="ln-link" onclick={open}>{t("Open")}</button>
  </div>
</div>
<style>
  .ln-item .ln-copy {flex:auto}
  input {flex:1 1 160px;min-width:0}
  .ln-link {margin-inline-start:auto}
  .st-chip {white-space:normal;height:auto;overflow-wrap:anywhere}
</style>
