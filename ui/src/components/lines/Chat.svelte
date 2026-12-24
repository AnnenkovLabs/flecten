<script lang="ts">
  import type { LinesLineState } from "../../../../shared/lines";
  import { useLines } from "../../lib/lines/store.svelte";
  import { conversation } from "../../lib/lines/chat";
  import { bubbleRows } from "../../lib/lines/bubbles";
  import { t } from "../../lib/i18n.svelte";
  import { server } from "../../lib/server/store.svelte";
  import { pickAttachments,pasteImage } from "../../lib/desktop";
  import { userPrompts } from "../../lib/composer/prompt-history.svelte";
  import Toast from "../Toast.svelte";
  import Composer from "../Composer.svelte";
  import QuestionDock from "../QuestionDock.svelte";
  import ApprovalDock from "../ApprovalDock.svelte";
  import LineList from "./LineList.svelte";

  let {item,onCommand}:{item:LinesLineState;onCommand:(name:string,args:string)=>void}=$props();
  const lines=useLines();
  const run=lines.run;
  const items=$derived(conversation(run.history.items,item));
  const rows=$derived(bubbleRows(items,item));
</script>
<LineList {item} {rows} thinking={run.busy || item.activity==="thinking"} onRepeat={prompt=>run.repeat(prompt)} />
<div class="dock">
  {#if server.link?.status==="offline"}<div class="offline" role="status">{t("The server is unreachable. Lines keeps working there; you'll see updates when it's back.")}</div>{/if}
  <Toast/>
  <QuestionDock items={run.view.questions.items}/>
  <ApprovalDock {items}/>
  <Composer lineChat running={run.busy} isTalker stopping={run.view.stopping}
    canContinue={false} controlCooldown={run.controls.coolingDown} onContinue={()=>run.controls.continue()}
    focusToken={0} placeholder={t("Message {0}",[item.line.name])} context={run.contextView}
    providers={run.info?.providers ?? []} provider={run.provider} model={run.model}
    reasoning={run.reasoning} difficulty={run.difficulty} variant={run.variant}
    queued={run.view.queued} sendMode="steer" files={run.files} contexts={run.contextMentions}
    commands={run.commands} historyPrompts={userPrompts(items)}
    onRequestFiles={()=>void run.loadFiles()} onPickAttachments={pickAttachments} onPasteImage={pasteImage}
    onCommand={(name,args)=>{if(!["new","terminal","rewind","export"].includes(name)) onCommand(name,args)}}
    onModelSelect={(provider,model)=>run.setModel(provider,model)}
    onReasoningChange={value=>run.setReasoning(value)} onDifficultyChange={run.setDifficulty}
    onVariantChange={value=>run.setVariant(value)} onSend={(...args)=>run.submit(...args)}
    onQueueSend={id=>run.task.sendQueued(id)} onQueueEdit={(id,text)=>run.task.editQueued(id,text)}
    onQueueRemove={id=>run.task.removeQueued(id)} onSendModeChange={run.setSendMode} onStop={run.stop}/>
</div>
<style>
  .dock {position:relative;flex:none}
  .offline {width:fit-content;max-width:calc(100% - 32px);margin:0 auto 8px;padding:4px 12px;border-radius:calc(12px * var(--round));background:var(--raised);color:var(--text-2);font-size:12px;text-align:center}
  /* Questions and approvals above the composer share the bubble look. */
  .dock :global(.q-dock),.dock :global(.approval-dock) {max-width:calc(var(--content-w) - 10px);padding:0 20px 8px}
  .dock :global(.q-card),.dock :global(.approval) {border:0;border-radius:calc(18px * var(--round));background:var(--raised);box-shadow:none;padding:12px 14px}
  .dock :global(.q-option),.dock :global(.q-custom) {border-radius:calc(12px * var(--round));box-shadow:none;background:color-mix(in srgb,var(--text) 5%,transparent)}
  .dock :global(.q-option.is-selected) {background:color-mix(in srgb,var(--lines) 22%,transparent)}
  .dock :global(.q-custom:focus-within) {box-shadow:inset 0 0 0 1px var(--lines)}
  .dock :global(.q-hint) {display:none}
  .dock :global(.approval-target) {border-radius:calc(12px * var(--round));box-shadow:none}
  @media(width < 720px) {.dock :global(.q-dock),.dock :global(.approval-dock) {padding-inline:12px}}
</style>
