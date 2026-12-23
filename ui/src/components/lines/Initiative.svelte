<script lang="ts">
  import type { LinesLine } from "../../../../shared/lines";
  import { t } from "../../lib/i18n.svelte";
  import Picture from "./Picture.svelte";
  let {draft=$bindable()}:{draft:LinesLine}=$props();
  const choices=$derived([
    {first:false,title:t("Only you"),text:t("It only answers.")},
    {first:true,title:t("{0} too",[draft.name]),text:t("When something is done, blocked on you, or needs your decision.")},
  ]);
</script>
<div class="choices" role="radiogroup" aria-label={t("Who writes first")}>
  {#each choices as {first,title,text}}
    <label class:chosen={draft.initiative===first} class:recommended={first}>
      <input type="radio" name="line-initiative" checked={draft.initiative===first} onchange={()=>draft.initiative=first}/>
      {#if first}<span class="badge">{t("Recommended")}</span>{/if}
      <span class="talk" class:first aria-hidden="true">
        <span class="mine"></span>
        <span class="theirs"><Picture line={{name:draft.name,shape:draft.shape}} size={22}/><i></i></span>
      </span>
      <span class="title">{title}</span>
      <span class="ln-meta">{text}</span>
    </label>
  {/each}
</div>
<style>
  .choices {display:grid;grid-template-columns:1fr 1fr;gap:8px;padding-top:6px}
  label {position:relative;display:grid;grid-template-rows:auto auto 1fr;gap:4px;padding:12px;border-radius:calc(12px * var(--round));background:var(--panel);box-shadow:inset 0 0 0 1px var(--line);cursor:pointer;transition:box-shadow var(--t-touch) var(--ease),background-color var(--t-touch) var(--ease)}
  label:hover {background:var(--raised)}
  label.recommended {box-shadow:inset 0 0 0 1px color-mix(in srgb,var(--primary) 45%,var(--line))}
  label.chosen {box-shadow:inset 0 0 0 1px var(--primary)}
  label.recommended.chosen {box-shadow:inset 0 0 0 2px var(--primary)}
  label:has(:focus-visible) {outline:2px solid var(--primary);outline-offset:1px}
  input {position:absolute;inset:0;margin:0;opacity:0;cursor:pointer}
  .badge {position:absolute;top:0;left:50%;translate:-50% -50%;padding:2px 9px;border-radius:999px;background:color-mix(in srgb,var(--primary) 24%,var(--panel));color:var(--primary);font-size:11px;font-weight:600;line-height:14px;white-space:nowrap;pointer-events:none;transition:background-color var(--t-touch) var(--ease),color var(--t-touch) var(--ease)}
  .chosen .badge {background:var(--primary);color:var(--on-primary)}
  .talk {display:flex;flex-direction:column;gap:6px;margin-bottom:8px;opacity:.55;transition:opacity var(--t-touch) var(--ease)}
  .talk.first {flex-direction:column-reverse}
  .chosen .talk {opacity:1}
  .mine {align-self:flex-end;width:44%;height:18px;border-radius:calc(9px * var(--round));background:var(--primary)}
  .theirs {display:flex;align-items:center;gap:6px;height:22px}
  .theirs i {width:58%;height:18px;border-radius:calc(9px * var(--round));background:var(--raised-hover)}
  .title {overflow-wrap:anywhere;color:var(--text);font-size:13px;font-weight:600}
</style>
