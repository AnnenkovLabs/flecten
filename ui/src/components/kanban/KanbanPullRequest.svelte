<script lang="ts">
  import { onMount } from "svelte";
  import { t } from "../../lib/i18n.svelte";
  import type { GitHubPull } from "../../lib/lines/github.svelte";
  import { useLines } from "../../lib/lines/store.svelte";
  import type { KanbanCard } from "../../lib/kanban/types";
  import Icon from "../Icon.svelte";
  import PullRequestChip from "./PullRequestChip.svelte";

  let { value = $bindable(), projectPath }: { value: KanbanCard["pullRequest"] | null; projectPath: string } = $props();
  const lines = useLines();
  const github = lines?.github;
  const owned = $derived(
    github?.data?.installations.flatMap((i) => i.repositories).filter((r) => r.lineId && (!projectPath || r.project === projectPath)) ?? [],
  );
  let picking = $state(false);
  let loading = $state(false);
  let failed = $state(false);
  let pulls = $state.raw<GitHubPull[]>([]);
  onMount(() => { void github?.refresh(); });

  async function pick() {
    picking = true;
    loading = true;
    failed = false;
    const found = await Promise.allSettled(owned.map((repo) => github!.pulls(repo.lineId!, repo.fullName)));
    pulls = found.flatMap((result) => (result.status === "fulfilled" ? result.value : []));
    failed = found.length > 0 && found.every((result) => result.status === "rejected");
    loading = false;
  }
  function choose(pull: GitHubPull) {
    value = { repo: pull.repo, number: pull.number, url: pull.url, state: "open" };
    picking = false;
  }
</script>

{#if github?.data?.connected && (value || owned.length)}
  <div class="st-field">
    <span class="st-label">{t("Pull request")}</span>
    {#if value}
      <div class="row">
        <PullRequestChip pullRequest={value} />
        <span class="repo">{value.repo}</span>
        <button class="st-btn st-btn--quiet st-btn--sm" type="button" onclick={() => (value = null)}>{t("Unlink")}</button>
      </div>
    {:else if picking}
      <div class="list" role="listbox" aria-label={t("Open pull requests")}>
        {#if loading}
          <span class="st-hint" role="status">{t("Loading…")}</span>
        {:else if failed}
          <span class="st-hint" role="alert">{t("Could not load pull requests.")}</span>
        {:else}
          {#each pulls as pull (pull.repo + pull.number)}
            <button class="item" type="button" role="option" aria-selected="false" onclick={() => choose(pull)}>
              <Icon name="branch" size={13} /><span class="title">{pull.title}</span><span class="num">{pull.repo}#{pull.number}</span>
            </button>
          {:else}
            <span class="st-hint">{t("No open pull requests.")}</span>
          {/each}
        {/if}
      </div>
      <div><button class="st-btn st-btn--quiet st-btn--sm" type="button" onclick={() => (picking = false)}>{t("Back")}</button></div>
    {:else}
      <div><button class="st-btn st-btn--sm" type="button" onclick={pick}><Icon name="branch" size={13} />{t("Link pull request")}</button></div>
    {/if}
  </div>
{/if}

<style>
  .row { display: flex; align-items: center; gap: 8px; flex-wrap: wrap; min-width: 0; }
  .repo { color: var(--text-2); font-size: 12.5px; min-width: 0; overflow-wrap: anywhere; flex: 1; }
  .list { display: grid; gap: 2px; max-height: 190px; overflow-y: auto; padding: 4px; border-radius: calc(10px * var(--round)); background: var(--panel); box-shadow: inset 0 0 0 1px var(--line); }
  .item { width: 100%; min-width: 0; display: flex; flex-wrap: wrap; align-items: center; gap: 8px; min-height: 34px; padding: 4px 8px; border-radius: calc(7px * var(--round)); text-align: start; color: var(--text); font-size: 13px; }
  .item:hover { background: var(--raised); }
  .title { flex: 1 1 12em; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .num { flex: none; margin-inline-start: auto; color: var(--muted); font-size: 12px; }
</style>
