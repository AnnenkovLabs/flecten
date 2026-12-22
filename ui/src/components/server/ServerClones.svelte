<script lang="ts">
  import { t } from "../../lib/i18n.svelte";
  import { call } from "../../lib/server/api";
  import { server } from "../../lib/server/store.svelte";
  import SettingsRow from "../settings/SettingsRow.svelte";

  let url = $state("");
  let pending = $state(false);
  let removing = $state("");
  const projects = $derived(server.info?.projects ?? []);

  async function clone(event: SubmitEvent) {
    event.preventDefault();
    if (!url.trim() || pending) return;
    pending = true;
    if (await server.run(() => call("server.clone", { url: url.trim() }))) {
      url = "";
      await server.load();
    }
    pending = false;
  }
  async function remove(path: string) {
    removing = "";
    if (await server.run(() => call("server.remove", { path }))) await server.load();
  }
</script>

<div class="st-group">
  <h3 class="st-group-title">{t("Projects on the server")}</h3>
  <div class="st-card">
    {#each projects as project (project.path)}
      <SettingsRow title={project.name} description={project.remote ?? ""}>
        {#if removing === project.path}
          <button class="st-btn st-btn--quiet st-btn--sm" type="button" onclick={() => (removing = "")}>{t("Cancel")}</button>
          <button class="st-btn st-btn--danger st-btn--sm" type="button" onclick={() => remove(project.path)}>{t("Remove")}</button>
        {:else}
          <button class="st-btn st-btn--quiet st-btn--sm" type="button" onclick={() => (removing = project.path)}>{t("Remove")}</button>
        {/if}
      </SettingsRow>
    {/each}
    <form class="st-row" onsubmit={clone}>
      <input class="st-input" type="url" spellcheck="false" autocomplete="off" placeholder="https://github.com/owner/repo" aria-label={t("Repository address")} bind:value={url} />
      <button class="st-btn st-btn--sm" type="submit" disabled={!url.trim() || pending} aria-busy={pending}>{pending ? t("Cloning") : t("Clone a repository")}</button>
    </form>
  </div>
  {#if projects.length}<p class="st-group-note">{t("Removing a project deletes its copy on the server. Your own files stay where they are.")}</p>{/if}
</div>

<style>
  form { flex-wrap: wrap; }
  form .st-input { flex: 1; min-width: 180px; }
</style>
