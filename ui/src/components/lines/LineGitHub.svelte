<script lang="ts">
  import { onMount } from "svelte";
  import type { LinesLine } from "../../../../shared/lines";
  import { t } from "../../lib/i18n.svelte";
  import { useLines } from "../../lib/lines/store.svelte";

  let {draft=$bindable(),connect}:{draft:LinesLine;connect:()=>void}=$props();
  const lines=useLines();
  const github=lines.github;
  const repos=$derived(github.data?.installations.flatMap(i=>i.repositories).filter(r=>r.lineId===draft.id)??[]);
  onMount(()=>{void github.refresh()});
  function triage(repo:string,on:boolean){
    draft.githubRepos[repo]={triage:on,triagePublic:on&&!!draft.githubRepos[repo]?.triagePublic};
  }
</script>
{#if github.data?.connected}
<section class="ln-group">
  <h3 class="ln-title">{t("GitHub")}</h3>
  <label class="st-switch">
    <span class="st-switch-copy"><span class="st-label">{t("Answers on GitHub")}</span></span>
    <input type="checkbox" bind:checked={draft.github}/><span class="st-switch-track"></span>
  </label>
  {#if draft.github}
    <div class="repos ln-stack">
      {#each repos as repo (repo.fullName)}
        {@const own=draft.githubRepos[repo.fullName]}
        <strong class="ln-label name">{repo.fullName}</strong>
        <label class="st-switch">
          <span class="st-switch-copy"><span class="st-label">{t("Triage new issues")}</span></span>
          <input type="checkbox" checked={own?.triage??false} onchange={e=>triage(repo.fullName,e.currentTarget.checked)}/><span class="st-switch-track"></span>
        </label>
        {#if own?.triage}
          <label class="st-switch sub">
            <span class="st-switch-copy">
              <span class="st-label">{t("Comment and label on GitHub")}</span>
              <span class="st-hint">{t("When off, suggestions come to you and you apply them.")}</span>
            </span>
            <input type="checkbox" bind:checked={draft.githubRepos[repo.fullName]!.triagePublic}/><span class="st-switch-track"></span>
          </label>
        {/if}
      {:else}
        <span class="st-hint">{t("Repositories of this line's projects show up here once the app can see them.")}</span>
      {/each}
    </div>
  {/if}
</section>
{:else if github.data}
  <div><button class="ln-link" onclick={connect}>{t("Connect GitHub")}</button></div>
{/if}
<style>
  .repos {gap:10px;padding-inline-start:14px;border-inline-start:2px solid var(--line)}
  .name {overflow-wrap:anywhere}
  .name:not(:first-child) {margin-top:8px}
  .sub {padding-inline-start:14px}
</style>
