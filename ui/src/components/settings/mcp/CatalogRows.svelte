<script lang="ts">
  import type { McpDraft } from "../../../../../shared/mcp";
  import { t } from "../../../lib/i18n.svelte";
  import { add } from "../../../lib/mcp/add.svelte";
  import { oneClick } from "../../../lib/mcp/draft";
  import { ourDescription } from "../../../lib/mcp/popular";
  import ServerIcon from "./ServerIcon.svelte";

  let { entries, publisher = false }: { entries: McpDraft[]; publisher?: boolean } = $props();
</script>

<div class="catalog-grid" style:--rows={publisher ? undefined : "1fr"}>
  <ul>
    {#each entries as entry (entry.id + (entry.publisher ?? ""))}
      <li class="st-card">
        <div class="mcp-row">
          <ServerIcon id={entry.publisher ? undefined : entry.id} name={entry.name} address={entry.server.kind === "remote" ? entry.server.url : undefined} src={entry.icon} />
          <span class="mcp-copy">
            <span class="mcp-name">{entry.name}</span>
            {#if entry.description}<span class="mcp-sub description">{ourDescription(entry.id, entry.description)}</span>{/if}
            {#if publisher && entry.publisher}<span class="mcp-sub">{entry.publisher}</span>{/if}
          </span>
          <span class="mcp-row-end">
            {#if entry.added}
              <span class="st-hint">{t("Added")}</span>
            {:else}
              <button class="st-btn st-btn--quiet" type="button" data-mcp-key={`draft:${entry.id}`} aria-label={`${oneClick(entry) ? t("Connect service") : t("Set up")}: ${entry.name}`} onclick={() => add.pick(entry, oneClick(entry))}>
                {oneClick(entry) ? t("Connect service") : t("Set up")}
              </button>
            {/if}
          </span>
        </div>
      </li>
    {/each}
  </ul>
</div>

<style>
  .catalog-grid { container-type: inline-size; }
  ul { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); grid-auto-rows: var(--rows, auto); gap: 8px; margin: 0; padding: 0; list-style: none; }
  li { display: grid; align-content: center; }
  .mcp-row { flex-wrap: nowrap; }
  .description { display: -webkit-box; overflow: hidden; -webkit-box-orient: vertical; -webkit-line-clamp: 2; line-clamp: 2; }
  @container (max-width: 620px) { ul { grid-template-columns: minmax(0, 1fr); } }
</style>
