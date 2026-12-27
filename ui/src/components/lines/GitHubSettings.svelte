<script lang="ts">
  import { onMount } from "svelte";
  import { t } from "../../lib/i18n.svelte";
  import { openLink } from "../../lib/lines/github.svelte";
  import { useLines } from "../../lib/lines/store.svelte";

  const lines=useLines();
  const github=lines.github;
  const data=$derived(github.data);
  const repos=$derived(data?.installations.flatMap(i=>i.repositories)??[]);
  let login=$state("");
  let editing=$state(false);
  let confirming=$state(false);
  const saved=$derived(data?.personLogin??"");
  /** Permission names as GitHub's own pages write them, so the person can match them. */
  const names:Record<string,string>={metadata:"Metadata",contents:"Contents",pull_requests:"Pull requests",issues:"Issues",checks:"Checks",actions:"Actions",workflows:"Workflows",vulnerability_alerts:"Dependabot alerts",security_events:"Code scanning alerts",secret_scanning_alerts:"Secret scanning alerts"};
  const open=(url:string)=>openLink(url).catch(e=>github.error=String(e));
  $effect(()=>{if(!editing) login=saved});
  onMount(()=>{
    void github.refresh();
    // The person accepts on GitHub and comes back.
    const back=()=>{if(data?.needs.length) void github.refresh()};
    window.addEventListener("focus",back);
    return ()=>window.removeEventListener("focus",back);
  });
  async function save(){
    await github.login(login.trim());
    editing=false;
  }
  async function disconnect(){
    confirming=false;
    await github.disconnect();
  }
</script>
<section class="ln-group">
  <h3 class="ln-title">{t("GitHub")}</h3>
  {#if !data?.connected}
    <span class="st-hint">{t("Lets your lines answer when someone mentions them on GitHub, and tell you when a check on your pull requests fails.")}</span>
    {#if github.waiting}
      <div class="ln-row ln-between">
        <span class="ln-row" role="status"><span class="dot" aria-hidden="true"></span>{t("Waiting for GitHub")}</span>
        <button class="st-btn" onclick={()=>github.stop()}>{t("Cancel")}</button>
      </div>
    {:else}
      <div class="ln-row"><button class="st-btn st-btn--primary" onclick={()=>github.connect()}>{t("Connect GitHub")}</button></div>
    {/if}
    {#if github.removeUrl}
      <div class="ln-row ln-between">
        <span class="st-hint">{t("GitHub is disconnected here. The app stays on GitHub until you delete it there.")}</span>
        <button class="st-btn" onclick={()=>openLink(github.removeUrl).catch(e=>github.error=String(e))}>{t("Delete the app")}</button>
      </div>
    {/if}
  {:else}
    {#if data.needs.length}
      <div class="ln-stack needs" role="status">
        <strong class="ln-label">{t("GitHub permissions are missing")}</strong>
        <span class="st-hint">{t("Your lines cannot do everything on GitHub until the app has these permissions.")}</span>
        {#each data.needs as need, index (need.url)}
          <span class="st-hint">{need.step==="app"?t("Add them to the app on GitHub, then accept them where it is installed."):t("Accept the new permissions for {0}.",[need.account??""])}</span>
          <ul>
            {#each need.permissions as permission (permission.name)}
              <li><span translate="no">{names[permission.name]??permission.name}</span><span class="ln-meta">{permission.level==="write"?t("Read and write"):t("Read")}</span></li>
            {/each}
          </ul>
          <div class="ln-row"><button class={["st-btn",index===0&&"st-btn--primary"]} onclick={()=>open(need.url)}>{need.step==="app"?t("Open app permissions"):t("Review and accept")}</button></div>
        {/each}
      </div>
    {/if}
    {#if data.error}<div class="ln-error" role="alert">{t("GitHub could not be checked: {0}",[data.error])}</div>{/if}
    <div class="ln-row ln-between"><span class="st-label">{t("Bot")}</span><span>{data.botLogin??data.appSlug}</span></div>
    <form class="st-field" onsubmit={e=>{e.preventDefault();void save()}}>
      <label class="st-label" for="gh-login">{t("Your GitHub login")}</label>
      <div class="ln-row">
        <input id="gh-login" class="st-input" autocomplete="off" spellcheck="false" bind:value={login} oninput={()=>editing=true}/>
        {#if editing && login.trim()!==saved}<button class="st-btn" type="submit" disabled={!login.trim()}>{t("Save")}</button>{/if}
      </div>
      <span class="st-hint">{t("Comments from you start work without asking for approval.")}</span>
    </form>
    <div class="st-field">
      <span class="st-label">{t("Repositories")}</span>
      {#each repos as repo (repo.fullName)}
        {@const owner=lines.find(repo.lineId??undefined)}
        <div class="ln-row ln-between repo">
          <span class="name">{repo.fullName}</span>
          <span class="ln-meta">{owner?owner.line.name:t("No line")}</span>
        </div>
      {:else}
        <span class="st-hint">{t("The app cannot see any repository yet.")}</span>
      {/each}
    </div>
    {#if confirming}
      <strong class="ln-label">{t("Disconnect GitHub?")}</strong>
      <span class="st-hint">{t("Your lines stop answering on GitHub. You can connect again at any time.")}</span>
      <div class="ln-row">
        <button class="st-btn" onclick={()=>confirming=false}>{t("Cancel")}</button>
        <button class="st-btn st-btn--danger" onclick={disconnect}>{t("Disconnect")}</button>
      </div>
    {:else}
      <div class="ln-row">
        <button class="st-btn" onclick={()=>github.addRepositories()}>{t("Add repositories")}</button>
        <button class="st-btn st-btn--danger" onclick={()=>confirming=true}>{t("Disconnect GitHub")}</button>
      </div>
    {/if}
  {/if}
  {#if github.error}<div class="ln-error" role="alert">{github.error}</div>{/if}
</section>
<style>
  input {flex:1;min-width:0}
  .needs {gap:8px;padding-inline-start:14px;border-inline-start:2px solid var(--warning)}
  ul {margin:0;padding:0;list-style:none}
  li {display:flex;justify-content:space-between;align-items:baseline;gap:12px}
  .repo {gap:12px;padding-block:2px}
  .name {min-width:0;overflow-wrap:anywhere}
  .dot {width:7px;height:7px;border-radius:50%;background:var(--warning)}
  @media (prefers-reduced-motion:no-preference) {.dot {animation:pulse 1s ease-in-out infinite alternate}}
  @keyframes pulse {to {opacity:.35}}
</style>
