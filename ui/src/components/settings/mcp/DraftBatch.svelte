<script lang="ts">
  import { SvelteSet } from "svelte/reactivity";
  import type { McpDraft } from "../../../../../shared/mcp";
  import { countLabel } from "../../../lib/format";
  import { t } from "../../../lib/i18n.svelte";
  import { add } from "../../../lib/mcp/add.svelte";
  import { complete, draftTarget, initialValues } from "../../../lib/mcp/draft";
  import { attempt, nav } from "../../../lib/mcp/servers.svelte";

  import ServerIcon from "./ServerIcon.svelte";

  let { drafts }: { drafts: McpDraft[] } = $props();
  const skipped = new SvelteSet<string>();
  let busy = $state(false);
  let error = $state("");
  const chosen = $derived(drafts.filter((draft) => !draft.added && !skipped.has(draft.id)));
  const local = $derived(drafts.some((draft) => draft.server.kind === "local"));

  const needs = (draft: McpDraft): boolean => Boolean(draft.missing) || !complete(draft, initialValues(draft.fields));

  async function connect(): Promise<void> {
    busy = true;
    const waiting = chosen.filter(needs);
    for (const draft of chosen.filter((draft) => !needs(draft))) {
      const values = Object.fromEntries(Object.entries(initialValues(draft.fields)).filter(([, value]) => value !== ""));
      error = await attempt({ type: "mcp.add", draft, values });
      if (error) break;
      // Added ones leave the choice, so a second try does not add them twice.
      skipped.add(draft.id);
    }
    busy = false;
    if (error) return;
    if (waiting.length) add.review(waiting);
    else nav.back();
  }
</script>

<div class="st-card">
  {#each drafts as draft (draft.id)}
    {@const target = draftTarget(draft, initialValues(draft.fields))}
    <label class="mcp-check">
      <input type="checkbox" disabled={Boolean(draft.added)} checked={!draft.added && !skipped.has(draft.id)} onchange={(event) => (event.currentTarget.checked ? skipped.delete(draft.id) : skipped.add(draft.id))} />
      <ServerIcon id={draft.publisher ? undefined : draft.id} name={draft.name} address={draft.server.kind === "remote" ? draft.server.url : undefined} />
      <span class="mcp-copy">
        <span class="mcp-name">{draft.name}</span>
        <span class="mcp-sub">{target.kind === "remote" ? t("Connects to {0}", [target.text]) : target.text}</span>
        {#if draft.added}<span class="mcp-sub">{t("This server is already added.")}</span>{/if}
      </span>
    </label>
  {/each}
</div>
{#if local}<p class="st-hint">{t("The program runs with the rights of your account.")}</p>{/if}
{#if error}<p class="st-error" role="alert">{error}</p>{/if}
<div class="mcp-actions mcp-end">
  <button class="st-btn st-btn--primary" type="button" disabled={busy || !chosen.length} onclick={connect}>
    {t("Connect {0}", [countLabel(chosen.length, "server")])}
  </button>
</div>
