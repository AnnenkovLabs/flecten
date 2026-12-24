<script lang="ts">
  import type { LinesLine } from "../../../../shared/lines";
  import { t } from "../../lib/i18n.svelte";
  import type { ProviderInfo } from "../../lib/types";
  import Icon from "../Icon.svelte";
  import ModelPicker from "../ModelPicker.svelte";
  import ModelDefaultRow from "../settings/ModelDefaultRow.svelte";
  let {draft=$bindable(),providers}:{draft:LinesLine;providers:ProviderInfo[]}=$props();
  const stops=[
    {key:"scoutModel",label:"Background checks",hint:"Looks for news",inherit:"Same as Talker"},
    {key:"gateModel",label:"Wake check",hint:"Decides if the news matters",inherit:"Small tasks"},
    {key:"fallbackModel",label:"Fallback",hint:"Steps in if that model fails",inherit:"Same as Talker"},
  ] as const;
  function choice(value:string|null) {
    for(const provider of providers) for(const model of Object.keys(provider.models))
      if(model===value || provider.id+"/"+model===value) return {provider:provider.id,model};
    return {provider:"",model:value ?? ""};
  }
</script>
<ModelDefaultRow title={t("This line")} {providers} choice={draft.model ?? undefined}
  reasoningDefault="low" inherit={t("Same as Talker")} onChange={choice=>draft.model=choice ?? null}/>
<div class="route">
  {#each stops as {key,label,hint,inherit}}
    <div class="stop" class:own={draft[key]}>
      <span class="node" aria-hidden="true"></span>
      <div class="copy"><span class="st-label">{t(label)}</span><span class="ln-meta">{t(hint)}</span></div>
      {#if draft[key]}<button class="st-icon-btn" aria-label={t(inherit)} data-tooltip={t(inherit)} onclick={()=>draft[key]=null}><Icon name="refresh" size={14}/></button>{/if}
      <ModelPicker {providers} {...choice(draft[key])} ariaLabel={t(label)} placeholder={t(inherit)}
        onSelect={(provider,model)=>draft[key]=provider+"/"+model}/>
    </div>
  {/each}
</div>
<style>
  .stop {position:relative;display:flex;align-items:center;gap:8px;min-height:52px;padding-left:28px}
  .stop:not(:last-child)::before {content:"";position:absolute;left:7px;top:50%;height:100%;border-left:2px solid var(--line-strong)}
  .node {position:absolute;z-index:1;left:2px;width:12px;height:12px;border-radius:50%;background:var(--surface);box-shadow:inset 0 0 0 2px var(--muted),0 0 0 3px var(--surface)}
  .own .node {background:var(--primary);box-shadow:0 0 0 3px var(--surface)}
  .copy {display:grid;gap:2px;flex:1;min-width:0}
  .copy .ln-meta {line-height:1.35}
</style>
