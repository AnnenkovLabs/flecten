<script lang="ts">
  import type { McpServerView } from "../../../../../shared/mcp";
  import { t } from "../../../lib/i18n.svelte";
  import { serverStatus } from "../../../lib/mcp/problems";
  import { nav, runFix, setEnabled, waitingSignIn } from "../../../lib/mcp/servers.svelte";
  import Icon from "../../Icon.svelte";
  import ServerIcon from "./ServerIcon.svelte";
  import ServerStatus from "./ServerStatus.svelte";

  let { servers }: { servers: McpServerView[] } = $props();
  /** The order that stays while the pointer or the keyboard is in the list. */
  let held = $state.raw<string[] | null>(null);
  const sorted = $derived(
    servers
      .map((server) => ({ server, status: serverStatus(server, waitingSignIn(server.id)) }))
      .sort((a, b) => Number(b.status.warn) - Number(a.status.warn) || a.server.name.localeCompare(b.server.name)),
  );
  const rows = $derived.by(() => {
    const order = held;
    if (!order) return sorted;
    const at = (id: string) => (order.includes(id) ? order.indexOf(id) : order.length);
    return [...sorted].sort((a, b) => at(a.server.id) - at(b.server.id));
  });
  const hold = () => (held ??= rows.map((row) => row.server.id));
</script>

<div class="st-section-head">
  <h2 id="settings-mcp">{t("MCP servers")}</h2>
  <button class="st-btn st-btn--primary" type="button" data-mcp-key="add" onclick={() => nav.go({ view: "add" })}>
    <Icon name="plus" size={14} />{t("Add server")}
  </button>
</div>
<p class="st-section-description">{t("Services and programs whose tools the agent can use.")}</p>
<div
  class="st-card"
  role="group"
  aria-label={t("MCP servers")}
  onpointerenter={hold}
  onpointerleave={() => (held = null)}
  onfocusin={hold}
  onfocusout={(event) => {
    if (!event.currentTarget.contains(event.relatedTarget as Node | null)) held = null;
  }}
>
  {#each rows as { server, status } (server.id)}
    <div class="mcp-row">
      <button class="mcp-row-main" type="button" data-mcp-key={`server:${server.id}`} onclick={() => nav.go({ view: "server", id: server.id })}>
        <ServerIcon id={server.id} name={server.name} address={server.target} src={server.icon} />
        <span class="mcp-copy">
          <span class="mcp-name">{server.name}</span>
          <ServerStatus {status} />
        </span>
      </button>
      <span class="mcp-row-end">
        {#if status.fix}
          {@const fix = status.fix}
          <button class="st-btn" type="button" onclick={() => runFix(server, fix)}>{fix.label}</button>
        {/if}
        {#if !server.module}
          <label class="st-switch">
            <input type="checkbox" aria-label={t("Turn on {0}", [server.name])} checked={server.enabled} onchange={(event) => setEnabled(server, event.currentTarget.checked)} />
            <span class="st-switch-track" aria-hidden="true"></span>
          </label>
        {/if}
      </span>
    </div>
  {/each}
</div>
