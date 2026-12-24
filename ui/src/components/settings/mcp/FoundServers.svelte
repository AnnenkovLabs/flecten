<script lang="ts">
  import { SvelteSet } from "svelte/reactivity";
  import type { McpFound } from "../../../../../shared/mcp";
  import { countLabel } from "../../../lib/format";
  import { t } from "../../../lib/i18n.svelte";
  import { add } from "../../../lib/mcp/add.svelte";
  import { nav } from "../../../lib/mcp/servers.svelte";
  import { extensions } from "../../../lib/settings/extensions.svelte";
  import Icon from "../../Icon.svelte";
  import ServerIcon from "./ServerIcon.svelte";

  type App = McpFound[number]["app"];
  const APPS: Record<App, string> = {
    "claude-code": "Claude Code",
    "claude-desktop": "Claude Desktop",
    codex: "Codex",
    cursor: "Cursor",
    vscode: "VS Code",
    windsurf: "Windsurf",
    gemini: "Gemini CLI",
    zed: "Zed",
  };
  const programs = $derived(
    add.found
      .map((entry) => ({ app: entry.app, servers: entry.servers.filter((server) => !server.added) }))
      .filter((entry) => entry.servers.length),
  );
  let open = $state("");
  let busy = $state(false);
  const skipped = new SvelteSet<string>();

  async function addChosen(app: App, ids: string[]): Promise<void> {
    busy = true;
    extensions.error = "";
    // Keeps this view while the list fills up behind it.
    if (nav.route.view === "list") nav.go({ view: "add" });
    try {
      const response = await extensions.mcpRequest({ type: "mcp.import", app, ids }, 180_000);
      if (response.mcpDrafts?.length) add.review(response.mcpDrafts, app);
      else nav.back();
    } catch (error) {
      extensions.error = error instanceof Error ? error.message : String(error);
    }
    busy = false;
  }
</script>

{#if programs.length}
  <div class="mcp-group">
    <h3 class="st-group-title">{t("On this computer")}</h3>
    <div class="st-card">
      {#each programs as { app, servers } (app)}
        {@const chosen = servers.filter((server) => !skipped.has(`${app}:${server.id}`)).map((server) => server.id)}
        <div>
          <button class="program" type="button" aria-expanded={open === app} onclick={() => (open = open === app ? "" : app)}>
            <ServerIcon id={app} name={APPS[app]} />
            <span class="mcp-copy">
              <span class="mcp-name">{APPS[app]}</span>
              <span class="mcp-sub">{countLabel(servers.length, "server")}</span>
            </span>
            <Icon name={open === app ? "chevron-down" : "chevron-right"} size={14} />
          </button>
          {#if open === app}
            {#each servers as server (server.id)}
              <label class="mcp-check">
                <input type="checkbox" checked={!skipped.has(`${app}:${server.id}`)} onchange={(event) => (event.currentTarget.checked ? skipped.delete(`${app}:${server.id}`) : skipped.add(`${app}:${server.id}`))} />
                <ServerIcon id={server.id} name={server.id} address={server.target} />
                <span class="mcp-copy"><span class="mcp-name">{server.id}</span><span class="mcp-sub">{server.target}</span></span>
              </label>
            {/each}
            <div class="mcp-row mcp-end">
              <button class="st-btn" type="button" disabled={busy || !chosen.length} onclick={() => addChosen(app, chosen)}>
                {t("Add {0}", [countLabel(chosen.length, "server")])}
              </button>
            </div>
          {/if}
        </div>
      {/each}
    </div>
  </div>
{/if}

<style>
  .program { display: flex; align-items: center; gap: 10px; width: 100%; min-height: 52px; padding: 6px 12px; color: var(--muted); text-align: start; }
  .program:focus-visible { outline: 2px solid var(--primary); outline-offset: -2px; }
</style>
