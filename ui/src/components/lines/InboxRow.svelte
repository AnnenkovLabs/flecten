<script lang="ts">
  import { linesSessionId } from "../../../../shared/lines";
  import { parseRecommendedLabel } from "../../../../shared/question";
  import { t } from "../../lib/i18n.svelte";
  import { baseName } from "../../lib/agent";
  import { githubApprovalTitle } from "../../lib/lines/github-approval";
  import { closeNote,type InboxResponse,type Snapshot } from "../../lib/lines/api";
  import { useLines } from "../../lib/lines/store.svelte";
  import {buildQuestionAnswers,canSubmitQuestionDraft,type QuestionDraft,toggleQuestionOption} from "../../lib/run/question-draft";
  import { riskLine } from "../../lib/lines/risks";
  import { approvalActionTitle } from "../../lib/permissions";
  import { relativeTime } from "../../lib/ui-polish";
  import Icon from "../Icon.svelte";

  let {item}:{item:Snapshot["inbox"][number]}=$props();
  const lines=useLines();
  let draft=$state<QuestionDraft>({selected:{},custom:{}});
  let reason=$state("");
  let pending=$state(false);
  let noting=$state(false);
  let note=$state("");
  const questions=$derived(item.questions??[]);
  const approval=$derived(item.kind==="approval");
  /** A task or the line itself stopped on this, so the row says who asks before what. */
  const asks=$derived(approval || item.kind==="question");
  const from=$derived([item.project?baseName(item.project):"",item.task].filter(Boolean).join(" · "));
  const heading=$derived(!approval?item.title
    :item.explanation||(item.title==="desktop"?t("Work on your screen?")
    :githubApprovalTitle({tool:item.title,risks:item.risks})??approvalActionTitle(item.action??"")));
  const risks=$derived(approval && item.title!=="github"?riskLine(item.risks):"");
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
    {#if asks}
      <div class="ln-row ln-meta">
        <span class="from">{from}</span>
        <time datetime={item.at}>{relativeTime(item.at)}</time>
      </div>
      <strong class="ln-label">{heading}</strong>
    {:else}
      <div class="ln-row ln-between">
        <strong class="ln-label">{heading}</strong>
        <time class="ln-meta" datetime={item.at}>{relativeTime(item.at)}</time>
      </div>
      {#if item.project}<span class="ln-meta">{item.project}</span>{/if}
    {/if}
    {#if approval && item.title!=="desktop"}<code class="target">{item.detail}</code>
    {:else if !questions.length}<span>{item.detail}</span>{/if}
    {#if risks}<span class="risks"><Icon name="info" size={14}/>{risks}</span>{/if}
    {#if approval && item.cwd}<details><summary>{t("Details")}</summary><code class="ln-meta">{item.cwd}</code></details>{/if}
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
      <button class="st-btn st-btn--primary" disabled={pending} onclick={()=>respond({approval:"allow_once"})}>{t("Allow once")}</button>
      <button class="st-btn" disabled={pending} onclick={()=>respond({approval:"deny"})}>{t("Deny")}</button>
      <button class="st-btn st-btn--quiet" aria-expanded={noting} disabled={pending} onclick={()=>noting=!noting}>{t("Deny with a note")}</button>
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
  {#if approval && noting}
    <form class="ln-row" onsubmit={e=>{e.preventDefault();void respond({approval:"deny",feedback:note.trim()})}}>
      <input class="st-input" aria-label={t("What should it do instead?")} placeholder={t("What should it do instead?")} bind:value={note} {@attach node=>node.focus()}/>
      <button class="st-icon-btn" aria-label={t("Send")} disabled={pending || !note.trim()}><Icon name="arrow-up"/></button>
    </form>
  {/if}
</div>
<style>
  .ln-item .ln-copy {flex:auto}
  input {flex:1 1 160px;min-width:0}
  .ln-row > .ln-link {margin-inline-start:auto}
  .from {flex:1;min-width:0}
  .target {font-family:var(--mono);font-variant-ligatures:none;display:block;max-height:120px;padding:8px 10px;overflow:auto;border-radius:calc(8px * var(--round));background:rgba(0,0,0,.22);box-shadow:inset 0 1px 2px rgba(0,0,0,.2);color:var(--text);font-size:12px;line-height:1.5;overflow-wrap:anywhere;white-space:pre-wrap}
  .risks {display:flex;align-items:flex-start;gap:6px;color:var(--warning);font-size:13px;line-height:1.45}
  .risks :global(svg) {flex:none;margin-top:2px}
  .st-chip {white-space:normal;height:auto;overflow-wrap:anywhere}
</style>
