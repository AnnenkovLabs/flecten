<script lang="ts">
  import type { LinesLineState } from "../../../../shared/lines";
  import { t } from "../../lib/i18n.svelte";
  import { useLines } from "../../lib/lines/store.svelte";
  import { recentDays, work } from "../../lib/lines/work";
  import Icon from "../Icon.svelte";
  let {item,onMemory}:{item:LinesLineState;onMemory:()=>void}=$props();
  const lines=useLines();
  const open=$derived(work(item).rows.length);
  const bars=$derived(recentDays(item.journal,Date.now()));
  const most=$derived(Math.max(1,...bars));
</script>
<div class="doors">
  <button onclick={()=>{lines.target=item.line.id;lines.panel="work"}}>
    <span class="count" class:none={!open}>{open}</span>{t("Work")}
  </button>
  <button data-tooltip={t("Edit in Atlas")} onclick={onMemory}>
    <span class="book"><Icon name="book" size={22}/></span>
    <span class="out">{t("Memory")}<Icon name="arrow-up-right" size={13}/></span>
  </button>
  <button onclick={()=>lines.showActivity(item.line.id)}>
    <span class="bars" aria-hidden="true">{#each bars as count}<i class:none={!count} style:height="{3+count/most*21}px"></i>{/each}</span>{t("Line activity")}
  </button>
</div>
<style>
  .doors {display:grid;grid-template-columns:repeat(3,minmax(0,1fr));gap:8px}
  button {display:grid;grid-template-rows:28px auto;align-items:end;justify-items:start;gap:8px;padding:12px;border-radius:calc(12px * var(--round));background:var(--panel);box-shadow:inset 0 0 0 1px var(--line);color:var(--text-2);font-size:13px;font-weight:500;text-align:start;overflow-wrap:anywhere;transition:background-color var(--t-touch) var(--ease),color var(--t-touch) var(--ease)}
  button:hover {background:var(--raised);color:var(--text)}
  .count {color:var(--primary);font-size:26px;font-weight:600;line-height:28px;font-variant-numeric:tabular-nums}
  .count.none {color:var(--muted)}
  .book {display:flex;color:var(--primary)}
  .out {display:flex;align-items:center;gap:4px}
  .bars {display:flex;align-items:flex-end;gap:4px;height:24px}
  .bars i {width:7px;border-radius:2px;background:var(--primary)}
  .bars i.none {background:var(--line-strong)}
</style>
