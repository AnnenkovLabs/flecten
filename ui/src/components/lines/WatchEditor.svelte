<script lang="ts">
  import { untrack } from "svelte";
  import { LinesWatchSchema,type LinesWatch,type LinesWhen } from "../../../../shared/lines";
  import { days,events,weekday } from "../../lib/lines/labels";
  import { useLines } from "../../lib/lines/store.svelte";
  import { t } from "../../lib/i18n.svelte";
  import Select from "../controls/Select.svelte";
  import Sheet from "./Sheet.svelte";

  let {watch,lineId,close}:{watch:LinesWatch|null;lineId:string;close:()=>void}=$props();
  const lines=useLines();
  const original=untrack(()=>watch);
  const form=$props.id();
  const options=$derived(events(lines.data?.plugins.flatMap(p=>p.events.map(event=>"plugin:"+p.module+"/"+event)) ?? []));
  let title=$state(original?.title ?? "");
  let instruction=$state(original?.instruction ?? "");
  let news=$state(original?.news ?? "");
  let until=$state(original?.until ?? "");
  let respectRest=$state(original?.respectRest ?? true);
  let command=$state(original?.check?.command ?? "");
  let cwd=$state(original?.check?.cwd ?? "");
  let timeout=$state(original?.check?.timeoutSeconds);
  const when=original?.when ?? {every:{minutes:30}};
  const modes=["Every","Daily","On event"] as const;
  let mode=$state<(typeof modes)[number]>("daily" in when?"Daily":"event" in when?"On event":"Every");
  const minutes="every" in when?when.every.minutes:30;
  let unit=$state(minutes%60?"minutes":"hours");
  let interval=$state(minutes%60?minutes:minutes/60);
  let selected=$state("daily" in when?[...when.daily.days]:days.slice(0,5));
  let time=$state("daily" in when?when.daily.time:"09:00");
  let eventName=$state("event" in when?when.event:"task.finished");
  let removing=$state(false);
  const next=$derived<LinesWhen>(mode==="Every"?{every:{minutes:interval*(unit==="hours"?60:1)}}:
    mode==="Daily"?{daily:{days:selected,time}}:{event:eventName});
  const draft=$derived(LinesWatchSchema.safeParse({
    id:original?.id ?? "",createdAt:original?.createdAt ?? "",...original,
    title:title.trim(),instruction,news,until:until || undefined,when:next,respectRest,
    check:command.trim()?{command,cwd:cwd||undefined,timeoutSeconds:timeout}:undefined
  }));
  async function save(event:SubmitEvent) {
    event.preventDefault();
    if(!draft.success) return;
    const value=draft.data;
    if(!original) { value.id=crypto.randomUUID();value.createdAt=new Date().toISOString(); }
    if(await lines.send({type:"lines.watches.save",lineId,watch:value})) close();
  }
  async function remove() {
    if(original && await lines.send({type:"lines.watches.delete",lineId,id:original.id})) close();
  }
</script>
<Sheet title={watch?t("Edit watch"):t("New watch")} {close}>
  <form id={form} class="ln-stack" onsubmit={save}>
    <label class="st-field">{t("Title")}<input class="st-input" bind:value={title} maxlength="120" required/></label>
    <label class="st-field">{t("What to look at")}<textarea class="st-textarea" rows="2" bind:value={instruction} maxlength="4000" required></textarea></label>
    <label class="st-field">{t("What counts as news")}<textarea class="st-textarea" rows="2" bind:value={news} maxlength="1000" required></textarea></label>
    <label class="st-field">{t("Stop when")}<input class="st-input" bind:value={until} maxlength="500"/></label>
    <div class="st-field">
      <span>{t("When")}</span>
      <div class="ln-segments" role="group" aria-label={t("When")}>
        {#each modes as option}
          <button type="button" aria-pressed={mode===option} onclick={()=>mode=option}>{t(option)}</button>
        {/each}
      </div>
    </div>
    {#if mode==="Every"}
      <div class="interval">
        <input class="st-input" type="number" aria-label={t("Every")} bind:value={interval} min={unit==="hours"?1:5} max={unit==="hours"?168:10080} required/>
        <div class="ln-segments" role="group" aria-label={t("Unit")}>
          {#each ["minutes","hours"] as const as option}
            <button type="button" aria-pressed={unit===option} onclick={()=>unit=option}>{t(option)}</button>
          {/each}
        </div>
      </div>
    {:else if mode==="Daily"}
      {#if time==="rest_end"}<button type="button" class="st-btn" onclick={()=>time="09:00"}>{t("End of rest")}</button>
      {:else}<input class="st-input" type="time" aria-label={t("Daily")} bind:value={time} required/>{/if}
      <div class="ln-row days">
        {#each days as day}
          <button class="st-chip" class:is-on={selected.includes(day)} type="button" aria-pressed={selected.includes(day)}
            onclick={()=>selected=selected.includes(day)?selected.filter(d=>d!==day):[...selected,day]}>{weekday(day)}</button>
        {/each}
      </div>
    {:else}
      <Select aria-label={t("On event")} bind:value={eventName} {options}/>
    {/if}
    <label class="st-switch">{t("Wait while I'm away")}<input type="checkbox" bind:checked={respectRest}/><span class="st-switch-track"></span></label>
    <details open={!!original?.check}>
      <summary>{t("Advanced")}</summary>
      <div class="ln-stack">
        <label class="st-field">{t("Only run when this command succeeds")}<input class="st-input" bind:value={command} placeholder={t("Command")}/></label>
        <div class="interval">
          <label class="st-field">{t("Folder")}<input class="st-input" bind:value={cwd}/></label>
          <label class="st-field">{t("Timeout (seconds)")}<input class="st-input" type="number" bind:value={timeout} min="1" max="600"/></label>
        </div>
        <span class="st-hint">{t("The command runs on this computer without asking. Its output is given to Lines.")}</span>
      </div>
    </details>
    {#if lines.error}<div class="ln-error" role="alert">{lines.error}</div>{/if}
  </form>
  {#snippet actions()}
    {#if removing}
      <span>{t("Delete {0}?",[title])}</span>
      <button class="st-btn" onclick={()=>removing=false}>{t("Cancel")}</button>
      <button class="st-btn st-btn--danger" onclick={remove}>{t("Delete")}</button>
    {:else}
      {#if watch}<button class="st-btn st-btn--danger" style:margin-right="auto" onclick={()=>removing=true}>{t("Delete")}</button>{/if}
      <button class="st-btn" onclick={close}>{t("Cancel")}</button>
      <button class="st-btn st-btn--primary" {form} type="submit" disabled={!draft.success}>{t("Save")}</button>
    {/if}
  {/snippet}
</Sheet>
<style>
  form {font-size:13px}
  .interval {display:grid;grid-template-columns:1fr 1fr;gap:10px}
  .days {gap:4px}
  .days button {flex:1;padding:0 6px}
  textarea.st-textarea {min-height:64px}
</style>
