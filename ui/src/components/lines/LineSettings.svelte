<script lang="ts">
  import { untrack } from "svelte";
  import { LinesLineCreateSchema,LinesLinePatchSchema,LinesLineSchema,LinesSettingsPatchSchema } from "../../../../shared/lines";
  import { useLines } from "../../lib/lines/store.svelte";
  import { changedFields } from "../../lib/lines/api";
  import { conversation } from "../../lib/lines/chat";
  import { activity } from "../../lib/lines/labels";
  import type { MessageKey } from "../../lib/i18n/catalogs";
  import { t } from "../../lib/i18n.svelte";
  import Picture from "./Picture.svelte";
  import Sheet from "./Sheet.svelte";
  import Identity from "./Identity.svelte";
  import Proposal from "./Proposal.svelte";
  import Initiative from "./Initiative.svelte";
  import LineDoors from "./LineDoors.svelte";
  import LineStage from "./LineStage.svelte";
  import ModelRoute from "./ModelRoute.svelte";
  import LineGitHub from "./LineGitHub.svelte";
  import SharedSettings from "./SharedSettings.svelte";

  const lines=useLines();
  const item=$derived(lines.find(lines.target));
  const creating=untrack(()=>lines.sheet==="new");
  const original=untrack(()=>creating?undefined:item?.line);
  let draft=$state(original ? structuredClone(original) : {
    ...LinesLineSchema.omit({name:true}).parse({id:"new",createdAt:""}),name:""
  });
  let template=$state("");
  const selected=$derived(lines.data?.templates.find(t=>t.id===template));
  /** A unit test keeps every template text in the catalogs. */
  const word=(text:string)=>t(text as MessageKey);
  function choose(id:string){
    template=id;
    draft.name=selected?word(selected.name):"";
    draft.shape=selected?.shape??"circle";
    draft.role=selected?word(selected.role):"";
  }
  const proposals=$derived(item ? conversation(lines.run.history.items,item).flatMap(row=>row.kind==="answer" && row.lineCard?.kind==="proposal"?[row.lineCard]:[]) : []);
  function memory(){
    lines.editPage(`lines/${draft.id}/memory.md`);
    close();
  }
  let shared=$state(false);
  const defaults=untrack(()=>lines.data?.settings);
  let common=$state(structuredClone(defaults));
  let removing=$state(untrack(()=>lines.sheet==="delete"));
  let pending=$state(false);
  const providers=$derived(lines.run.info?.providers ?? []);
  const channels=$derived(lines.data?.plugins.flatMap(p=>p.channels.map(c=>p.module+"/"+c)) ?? []);
  function close(){lines.sheet=null;lines.error=""}
  async function save() {
    pending=true;
    const {id,createdAt,...patch}=$state.snapshot(draft);
    if(creating) {
      const {name,shape,role,projects}=draft;
      await lines.create({...LinesLineCreateSchema.parse({name,shape,role,projects}),...(template?{template}:{})});
    } else {
      const result=LinesLinePatchSchema.safeParse(changedFields(original,patch));
      const settings=LinesSettingsPatchSchema.safeParse(changedFields(defaults,common));
      if (!result.success || !settings.success) lines.error=t("The core returned an invalid response.");
      else {
        const localChanged=Object.keys(result.data).length>0;
        const sharedChanged=Object.keys(settings.data).length>0;
        if((!localChanged || await lines.send({type:"lines.line.update",id,patch:result.data})) &&
          (!sharedChanged || await lines.send({type:"lines.settings.change",patch:settings.data}))) close();
      }
    }
    pending=false;
  }
  async function remove() {
    if(await lines.send({type:"lines.line.delete",id:draft.id})) close();
  }
</script>
<Sheet title={creating?t("New line"):t("Settings")} {close}>
  {#if !creating && item && lines.data}
    <div class="ln-segments" role="group" aria-label={t("Settings")}>
      <button aria-pressed={!shared} onclick={()=>shared=false}>{item.line.name}</button>
      <button aria-pressed={shared} onclick={()=>shared=true}>{t("All lines")}</button>
    </div>
  {/if}
  {#if shared && common && lines.data}
    <SharedSettings bind:common data={lines.data} {close}/>
  {:else if removing}
    <strong class="ln-label">{t("Delete {0}?",[draft.name])}</strong>
    <span class="st-hint">{t("Stops its tasks and watches. Its memory pages stay in Atlas.")}</span>
    <div class="ln-row">
      <button class="st-btn" onclick={()=>lines.sheet==="delete"?close():removing=false}>{t("Cancel")}</button>
      <button class="st-btn st-btn--danger" onclick={remove}>{t("Delete")}</button>
    </div>
  {:else}
    {#if creating}
      <div class="ln-segments templates">
        <button aria-pressed={!template} onclick={()=>choose("")}>{t("Blank")}</button>
        {#each lines.data?.templates??[] as choice}
          <button aria-pressed={template===choice.id} onclick={()=>choose(choice.id)} data-tooltip={word(choice.role)}>
            <span class="ln-row"><Picture line={choice} size={24}/>{word(choice.name)}</span>
            <span class="ln-meta">{word(choice.role)}</span>
          </button>
        {/each}
      </div>
      {#each selected?.watches??[] as watch}<span class="ln-meta">{t("Watch: {0}",[word(watch.title)])}</span>{/each}
    {/if}
    {#if creating}<LineStage bind:draft/>{:else if item}
      {@const paused=lines.data?.paused || item.paused}
      <LineStage bind:draft activity={item.activity} {paused}>
        <div class="now">
          <span class="ln-meta">{paused?t("Paused"):item.doing ?? t(activity[item.activity])}</span>
          <button class="st-btn" disabled={lines.data?.paused} data-tooltip={item.paused?undefined:t("Stops its background work and the tasks it started.")}
            onclick={()=>lines.send({type:item.paused?"lines.resume":"lines.pause",lineId:draft.id})}>{item.paused?t("Resume"):t("Pause")}</button>
        </div>
      </LineStage>
      <LineDoors {item} onMemory={memory}/>
    {/if}
    <Identity bind:draft/>
    {#if !creating && item}
      <section class="ln-group">
        <h3 class="ln-title">{t("Who writes first")}</h3>
        <Initiative bind:draft/>
        <label class="st-switch">
          <span class="st-label">{t("Look into stuck tasks in my projects")}</span>
          <input type="checkbox" bind:checked={draft.incidents}/><span class="st-switch-track"></span>
        </label>
      </section>
      {#if item.proposals.length}
        <section class="ln-group">
          <h3 class="ln-title">{t("Proposed skills")}</h3>
          {#each item.proposals as proposal (proposal.name)}
            <Proposal lineId={item.line.id} {proposal} text={proposals.find(p=>p.name===proposal.name)?.text}/>
          {/each}
        </section>
      {/if}
      <section class="ln-group">
        <h3 class="ln-title">{t("Models")}</h3>
        <ModelRoute bind:draft {providers}/>
      </section>
      <LineGitHub bind:draft connect={()=>shared=true}/>
      {#if channels.length}
        <section class="ln-group">
          <h3 class="ln-title">{t("Plugin channels")}</h3>
          <div class="ln-chips">
            {#each channels as channel}
              <button type="button" class="ln-chip" aria-pressed={draft.channels.includes(channel)}
                onclick={()=>draft.channels=draft.channels.includes(channel)?draft.channels.filter(c=>c!==channel):[...draft.channels,channel]}><span>{channel}</span></button>
            {/each}
          </div>
        </section>
      {/if}
      {#if lines.list.length>1}
        <div class="remove"><button class="st-btn st-btn--danger" onclick={()=>removing=true}>{t("Delete {0}",[item.line.name])}</button></div>
      {/if}
    {/if}
  {/if}
  {#snippet actions()}
    {#if lines.error}<div class="ln-error" role="alert">{lines.error}</div>{/if}
    {#if !removing || shared}
      <button class="st-btn" onclick={close}>{t("Cancel")}</button>
      <button class="st-btn st-btn--primary" disabled={!draft.name.trim() || pending || !LinesLineSchema.safeParse(draft).success} onclick={save}>{creating?t("Create"):t("Save")}</button>
    {/if}
  {/snippet}
</Sheet>
<style>
  .ln-error {flex:1 1 0;min-width:0}
  .now {display:flex;flex-wrap:wrap;align-items:center;justify-content:center;gap:4px 12px}
  .remove {margin-top:12px;padding-top:16px;border-top:1px solid var(--line)}
  .ln-segments.templates {display:grid;grid-template-columns:1fr 1fr;align-items:stretch}
  .templates button {text-align:start;padding-block:8px}
  .templates .ln-meta {display:-webkit-box;-webkit-line-clamp:2;line-clamp:2;-webkit-box-orient:vertical;overflow:hidden;margin-top:4px;white-space:normal}
</style>
