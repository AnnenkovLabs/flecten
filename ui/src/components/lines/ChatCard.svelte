<script lang="ts">
  import type { LineCard } from "../../lib/lines/chat";
  import { useLines } from "../../lib/lines/store.svelte";
  import { taskLabel } from "../../lib/lines/labels";
  import { t } from "../../lib/i18n.svelte";
  import { baseName } from "../../lib/agent";
  import ToolDetailBody from "../ToolDetailBody.svelte";
  import { issueLink,openLink } from "../../lib/lines/github.svelte";
  import { toast } from "../../lib/toast.svelte";
  import Icon from "../Icon.svelte";
  import Proposal from "./Proposal.svelte";

  let {card}:{card:LineCard}=$props();
  const lines=useLines();
  const line=$derived(lines.current);
</script>

{#if card.kind==="task"}
  {@const task=card.task}
  <div class="bubble ln-row task">
    <Icon name="tasks" size={16}/>
    <div class="ln-copy"><span class="ln-meta">{baseName(task.project)}</span><strong class="ln-label">{task.title}</strong></div>
    <span class="ln-pill" class:active={task.state==="running"} class:warn={task.state==="failed"}>{taskLabel(task)}</span>
    <button class="st-btn" onclick={()=>lines.navigate(task.project,task.sessionId)}>{t("Open")}</button>
  </div>
{:else if card.kind==="watch"}
  <div class="ln-row ln-meta"><Icon name="eye" size={14}/>{card.text}</div>
{:else if card.kind==="github"}
  <button class="ln-row ln-meta reply" onclick={()=>openLink(issueLink(card.repo,card.number)).catch(e=>toast.error(String(e)))}>
    <Icon name="branch" size={14}/>{t("Replied on {0}",[`${card.repo}#${card.number}`])}
  </button>
{:else if card.kind==="ask"}
  <div class="bubble"><ToolDetailBody action={card.action}/></div>
{:else if card.kind==="proposal" && line}
  <div class="bubble"><Proposal lineId={line.line.id} proposal={card} text={card.text}/></div>
{/if}
<style>
  .reply {margin-inline-start:14px}
  .reply:hover {color:var(--text);text-decoration:underline}
  .task {flex-wrap:nowrap;gap:10px;max-width:min(100%,460px)}
  .task .ln-copy {gap:2px}
  .bubble :global(.ln-card) {padding:0;border:0;background:none}
</style>
