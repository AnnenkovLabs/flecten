<script lang="ts">
  import { onMount } from "svelte";
  import { requestAgent } from "../../lib/desktop";
  import { t } from "../../lib/i18n.svelte";
  import type { ProjectSessions } from "../../lib/run/projects.svelte";
  import { server } from "../../lib/server/store.svelte";

  let projects = $state<ProjectSessions[]>([]);
  let busy = $state(false);
  const shared = $derived(new Set(server.link?.shared ?? []));

  onMount(async () => {
    const response = await requestAgent({ type: "projects.list" }).catch(() => undefined);
    projects = (response?.projects ?? []).filter((p) => !p.lines && p.projectRoot !== null && !p.location);
  });
  async function toggle(path: string, on: boolean) {
    busy = true;
    const next = new Set(shared);
    if (on) next.add(path);
    else next.delete(path);
    await server.share([...next]);
    busy = false;
  }
</script>

{#if projects.length}
  <div class="st-group">
    <h3 class="st-group-title">{t("Projects the server can use")}</h3>
    <div class="st-card">
      {#each projects as project (project.path)}
        <label class="st-switch st-row">
          <span class="st-switch-copy">
            <strong>{project.name}</strong>
            <span>{project.path}</span>
          </span>
          <input type="checkbox" checked={shared.has(project.path)} disabled={busy} onchange={(event) => void toggle(project.path, event.currentTarget.checked)} />
          <span class="st-switch-track" aria-hidden="true"></span>
        </label>
      {/each}
    </div>
    <p class="st-group-note">{t("The server can run agents in these projects while this computer is online.")}</p>
  </div>
{/if}
