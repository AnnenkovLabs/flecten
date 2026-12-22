<script lang="ts">
  import type { LinesState,LinesSettings } from "../../../../shared/lines";
  import { useLines } from "../../lib/lines/store.svelte";
  import { rhythmGroups,presenceLabel } from "../../lib/lines/rhythm";
  import { t } from "../../lib/i18n.svelte";
  import { settings } from "../../lib/settings.svelte";
  import DayTrack from "./DayTrack.svelte";
  import MoveLines from "../server/MoveLines.svelte";
  import GitHubSettings from "./GitHubSettings.svelte";
  let {data,common=$bindable(),close}:{data:LinesState;common:LinesSettings;close:()=>void}=$props();
  const lines=useLines();
  const statuses={running:"Running",stopped:"Stopped",failed:"Failed"} as const;
</script>
<div class="ln-row ln-between">
  <button class="st-btn" onclick={()=>lines.send({type:data.paused?"lines.resume":"lines.pause"})}>{data.paused?t("Resume all"):t("Pause all lines")}</button>
</div>
<MoveLines inLines />
<div class="ln-group">
  <label class="st-switch">
    <span class="st-label">{t("Lines sees what you do in Flecten")}</span>
    <input type="checkbox" bind:checked={common.awareness}/><span class="st-switch-track"></span>
  </label>
  <span class="st-hint">{t("What you press and open: the latest of these actions go to the model with your message, never what you type.")}</span>
</div>
<GitHubSettings />
<section class="ln-group">
  <h3 class="ln-title">{t("Your day")}</h3>
  {#if data.rhythm.daysObserved<7}
    <span>{t("Learning your rhythm: {0} of 7 days",[data.rhythm.daysObserved])}</span>
    <div class="learned" aria-hidden="true">{#each {length:7} as _,i}<i class:seen={i<data.rhythm.daysObserved}></i>{/each}</div>
  {:else}
    <div class="ln-copy">
      {#each rhythmGroups(data.rhythm) as group}<span>{group}</span>{/each}
      <span class="ln-meta">{presenceLabel(data.presence)}</span>
    </div>
  {/if}
  <div class="st-field">
    <span class="st-label">{t("Quiet hours")}</span>
    <div class="ln-segments" role="group" aria-label={t("Quiet hours")}>
      <button aria-pressed={!common.quietHours} onclick={()=>common.quietHours=null}>{t("Learned")}</button>
      <button aria-pressed={!!common.quietHours} onclick={()=>common.quietHours??={from:"22:00",to:"08:00"}}>{t("Fixed")}</button>
    </div>
    {#if common.quietHours}
      <DayTrack times={[common.quietHours.from,common.quietHours.to]} labels={[t("From"),t("To")]}
        onChange={(i,time)=>{if(common.quietHours) common.quietHours[i?"to":"from"]=time}}/>
    {/if}
  </div>
  <div class="st-field">
    <span class="st-label">{t("Digest")}</span>
    <div class="ln-segments" role="group" aria-label={t("Digest")}>
      <button aria-pressed={common.digestTime===null} onclick={()=>common.digestTime=null}>{t("When I'm back")}</button>
      <button aria-pressed={common.digestTime!==null} onclick={()=>common.digestTime??="09:00"}>{t("At a set time")}</button>
    </div>
    {#if common.digestTime!==null}
      <DayTrack times={[common.digestTime]} labels={[t("Digest")]} onChange={(_,time)=>common.digestTime=time}/>
    {/if}
  </div>
</section>
<div class="ln-group ln-row ln-between">
  <h3 class="ln-title">{t("Plugins")}</h3>
  <button class="ln-link" onclick={()=>{close();void settings.openPanel("modules")}}>{t("Modules")}</button>
</div>
{#each data.plugins as plugin}
  {#if plugin.channels.length || plugin.events.length}
    <div class="ln-copy">
      <div class="ln-row ln-between">{plugin.module}<span class="ln-pill">{t(statuses[plugin.status])}</span></div>
      {#if plugin.channels.length}<span class="ln-meta">{t("Channels")}: {plugin.channels.join(", ")}</span>{/if}
      {#if plugin.events.length}<span class="ln-meta">{t("Events")}: {plugin.events.join(", ")}</span>{/if}
    </div>
  {/if}
{/each}
<style>
  section {font-size:13px}
  .st-field {margin-top:8px}
  .learned {display:grid;grid-template-columns:repeat(7,1fr);gap:4px}
  .learned i {height:6px;border-radius:3px;background:var(--raised)}
  .learned i.seen {background:var(--primary)}
</style>
