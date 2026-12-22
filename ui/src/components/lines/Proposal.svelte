<script lang="ts">
  import { useLines } from "../../lib/lines/store.svelte";
  import { t } from "../../lib/i18n.svelte";
  import Markdown from "../Markdown.svelte";
  let {lineId,proposal,text}:{lineId:string;proposal:{name:string;description:string};text?:string|undefined}=$props();
  const lines=useLines();
</script>
<section class="ln-card ln-stack">
  <div class="ln-copy"><strong class="ln-label">{proposal.name}</strong>{proposal.description}</div>
  {#if text}<details><summary>{t("Show")}</summary><Markdown {text}/></details>{/if}
  <div class="ln-row">
    <button class="st-btn st-btn--primary" onclick={()=>lines.send({type:"lines.skill.approve",lineId,name:proposal.name})}>{t("Add skill")}</button>
    <button class="st-btn" onclick={()=>lines.send({type:"lines.skill.discard",lineId,name:proposal.name})}>{t("Discard")}</button>
  </div>
</section>
