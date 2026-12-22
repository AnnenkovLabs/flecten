<script lang="ts">
  import type { LinesLine } from "../../../../shared/lines";
  import { useLines } from "../../lib/lines/store.svelte";
  import { t } from "../../lib/i18n.svelte";
  import RoleInput from "./RoleInput.svelte";

  let {draft=$bindable()}:{draft:LinesLine}=$props();
  const lines=useLines();
  const projects=$derived(lines.run.directories.entries.filter(project=>!project.lines && project.projectRoot!==null));
  function toggle(path:string) {
    const list=draft.projects ?? [];
    draft.projects=list.includes(path)?list.filter(p=>p!==path):[...list,path];
  }
  /** A project named in the role has to be one the line can see. */
  function reach(path:string) {
    if(draft.projects && !draft.projects.includes(path)) toggle(path);
  }
</script>
<section class="ln-group">
  <h3 class="ln-title">{t("What is it for?")}</h3>
  <RoleInput bind:value={draft.role} {projects} onProject={reach}/>
</section>
<section class="ln-group">
  <h3 class="ln-title">{t("Projects")}</h3>
  <div class="ln-segments" role="group" aria-label={t("Projects")}>
    <button type="button" aria-pressed={draft.projects===null} onclick={()=>draft.projects=null}>{t("All projects")}</button>
    <button type="button" aria-pressed={draft.projects!==null} onclick={()=>draft.projects??=[]}>{t("Only these")}</button>
  </div>
  {#if draft.projects}
    <div class="ln-chips">
      {#each projects as project}
        <button type="button" class="ln-chip" aria-pressed={draft.projects.includes(project.path)} data-tooltip={project.path} onclick={()=>toggle(project.path)}><span>{project.name}</span></button>
      {/each}
    </div>
  {/if}
</section>
