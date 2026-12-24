<script lang="ts">
  import { SvelteSet } from "svelte/reactivity";
  import { MCP_ACCESS, type McpAccess, type McpServerView, type McpToolView } from "../../../../../shared/mcp";
  import { t } from "../../../lib/i18n.svelte";
  import { setAccess } from "../../../lib/mcp/servers.svelte";
  import Select from "../../controls/Select.svelte";
  import Icon from "../../Icon.svelte";

  let { server }: { server: McpServerView } = $props();
  let query = $state("");
  const expanded = new SvelteSet<string>();
  const tools = $derived(server.tools.filter((tool) => !tool.appOnly));
  const on = $derived(tools.filter((tool) => tool.access !== "off").length);
  const groups = $derived.by(() => {
    const needle = query.trim().toLocaleLowerCase();
    const found = needle
      ? tools.filter((tool) => `${tool.title} ${tool.name} ${tool.description}`.toLocaleLowerCase().includes(needle))
      : tools;
    return [
      { title: t("Can change something"), tools: found.filter((tool) => tool.readOnly !== true) },
      { title: t("Only reads"), tools: found.filter((tool) => tool.readOnly === true) },
    ].filter((group) => group.tools.length);
  });
  const labels = $derived<Record<McpAccess, string>>({
    default: t("As in Access"),
    allow: t("Always allow"),
    ask: t("Always ask"),
    off: t("Off"),
  });
  const options = $derived(MCP_ACCESS.map((value) => ({ value, label: labels[value] })));
  const shared = (list: McpToolView[]): McpAccess | undefined =>
    list.every((tool) => tool.access === list[0]?.access) ? list[0]?.access : undefined;
</script>

{#if tools.length}
  <div class="mcp-group">
    <div class="mcp-group-head">
      <h3 class="st-block-title">{t("Tools")}</h3>
      <span class="st-hint">{t("{0} of {1} on", [on, tools.length])}</span>
    </div>
    <p class="st-hint">{t("The agent loads a tool only when it needs it, so many tools do not slow it down.")}</p>
    {#if tools.length >= 12}
      <label class="st-search"><Icon name="search" size={14} /><input type="search" bind:value={query} placeholder={t("Search")} aria-label={t("Search")} /></label>
    {/if}
    {#each groups as group (group.title)}
      <div class="st-card">
        <div class="tool group-head">
          <h4 class="st-group-title">{group.title}</h4>
          <Select
            class="st-input access"
            aria-label={group.title}
            value={shared(group.tools)}
            placeholder={t("Different")}
            {options}
            onchange={(access) => access && setAccess(server, group.tools.map((tool) => tool.name), access)}
          />
        </div>
        {#each group.tools as tool (tool.name)}
          <div class="tool">
            <button class="mcp-copy copy" type="button" aria-expanded={expanded.has(tool.name)} onclick={() => (expanded.has(tool.name) ? expanded.delete(tool.name) : expanded.add(tool.name))}>
              <span class="mcp-name">{tool.title || tool.name}</span>
              {#if tool.description}<span class="mcp-sub" class:clamp={!expanded.has(tool.name)}>{tool.description}</span>{/if}
            </button>
            {#if tool.app}
              <span class="widget" role="img" aria-label={t("Shows its result as a widget")} data-tooltip={t("Shows its result as a widget")}><Icon name="grid" size={14} /></span>
            {/if}
            <Select
              class="st-input access"
              aria-label={tool.title || tool.name}
              value={tool.access}
              {options}
              onchange={(access) => access && setAccess(server, [tool.name], access)}
            />
          </div>
        {/each}
      </div>
    {:else}
      <p class="st-hint" role="status">{t("No results found.")}</p>
    {/each}
  </div>
{:else if !server.enabled}
  <p class="st-hint">{t("Turn the server on to see its tools.")}</p>
{:else if server.state === "ready"}
  <p class="st-hint">{t("This server has no tools.")}</p>
{/if}

<style>
  .tool { display: flex; align-items: center; gap: 10px; min-height: 48px; padding: 6px 12px; }
  .group-head { justify-content: space-between; min-height: 44px; }
  .copy { min-height: 32px; justify-content: center; border-radius: calc(6px * var(--round)); text-align: start; }
  .copy:focus-visible { outline: 2px solid var(--primary); outline-offset: 1px; }
  .clamp { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .widget { display: grid; flex: none; place-items: center; width: 32px; height: 32px; color: var(--muted); }
  .tool :global(.access) { flex: none; width: 172px; max-width: 45%; }
</style>
