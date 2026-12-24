<script lang="ts">
  import { onMount, untrack } from "svelte";
  import { openExternal } from "../../../lib/desktop";
  import { t } from "../../../lib/i18n.svelte";
  import { ourDescription } from "../../../lib/mcp/popular";
  import { serverStatus, type Focus } from "../../../lib/mcp/problems";
  import { attempt, nav, removeServer, runFix, setEnabled, waitingSignIn } from "../../../lib/mcp/servers.svelte";
  import { extensions } from "../../../lib/settings/extensions.svelte";
  import CopyButton from "../../CopyButton.svelte";
  import Icon from "../../Icon.svelte";
  import ServerConnection from "./ServerConnection.svelte";
  import ServerData from "./ServerData.svelte";
  import ServerIcon from "./ServerIcon.svelte";
  import ServerStatus from "./ServerStatus.svelte";
  import ServerTools from "./ServerTools.svelte";

  let { id, focus }: { id: string; focus?: Focus | undefined } = $props();
  const server = $derived(extensions.mcp?.servers.find((entry) => entry.id === id));
  const status = $derived(server ? serverStatus(server, waitingSignIn(server.id)) : undefined);
  const website = $derived(server?.website && URL.canParse(server.website) ? new URL(server.website) : undefined);
  const log = $derived(
    extensions.mcp?.logs.filter((line) => line.server === id).map((line) => line.message).join("\n") ?? "",
  );
  let title = $state<HTMLElement>();
  let detailsOpen = $state(untrack(() => focus === "details"));
  let logOpen = $state(untrack(() => focus === "log"));
  let removing = $state(false);

  onMount(() => {
    const box = document.querySelector(".main-scroll");
    if (box) box.scrollTop = 0;
    if (focus === "log" || focus === "details")
      requestAnimationFrame(() => document.querySelector<HTMLElement>(`[data-mcp-part="${focus}"] summary`)?.focus());
    else if (!focus) title?.focus({ preventScroll: true });
  });

  async function signOut(): Promise<void> {
    extensions.error = await attempt({ type: "mcp.oauth.signout", id });
  }
</script>

<div class="mcp-head">
  <button class="st-icon-btn" type="button" aria-label={t("Back")} data-tooltip={t("Back")} onclick={() => nav.back()}><Icon name="back" size={16} /></button>
  {#if server}<ServerIcon {id} name={server.name} address={server.target} src={server.icon} large />{/if}
  <h2 id="settings-mcp" tabindex="-1" bind:this={title}>{server?.name ?? id}</h2>
  {#if server && !server.module}
    <label class="st-switch">
      <input type="checkbox" aria-label={t("Turn on {0}", [server.name])} checked={server.enabled} onchange={(event) => setEnabled(server, event.currentTarget.checked)} />
      <span class="st-switch-track" aria-hidden="true"></span>
    </label>
  {/if}
</div>

{#if !server}
  <p class="st-hint" role="status">{t("This server is no longer here.")}</p>
{:else}
  {#if website || server.description || server.module}
    <div class="about">
      {#if server.module}<span class="st-hint">{t("From module {0}", [server.module])}</span>{/if}
      {#if server.description}<p class="mcp-sub">{ourDescription(id, server.description)}</p>{/if}
      {#if website}
        {@const url = website}
        <button class="mcp-link" type="button" onclick={() => openExternal(url.href)}>{url.host}<Icon name="arrow-up-right" size={12} /></button>
      {/if}
    </div>
  {/if}

  {#if status && (status.warn || status.fix || server.state !== "ready")}
    <div class="st-card">
      <div class="mcp-row">
        <span class="mcp-copy"><ServerStatus {status} /></span>
        {#if status.fix && !(status.fix.kind === "open" && status.fix.focus === "details")}
          {@const fix = status.fix}
          <button class="st-btn" type="button" onclick={() => runFix(server, fix)}>{fix.label}</button>
        {/if}
      </div>
      {#if server.problem?.detail}
        <details data-mcp-part="details" bind:open={detailsOpen}>
          <summary class="summary">{t("Details")}<Icon name="chevron-down" size={14} /></summary>
          <div class="mcp-block mcp-under">
            <pre class="mcp-code mcp-log">{server.problem.detail}</pre>
            <div class="mcp-actions mcp-end"><CopyButton text={server.problem.detail} label={t("Copy")} caption={t("Copy")} /></div>
          </div>
        </details>
      {/if}
    </div>
  {/if}

  <ServerTools {server} />
  <ServerData {id} />
  {#if !server.module}<ServerConnection {server} {focus} />{/if}

  <details class="st-details" data-mcp-part="log" bind:open={logOpen}>
    <summary><span class="st-block-title">{t("Log")}</span><Icon name="chevron-down" size={14} class="st-chevron" /></summary>
    <div class="mcp-block mcp-under">
      <pre class="mcp-code mcp-log">{log || t("No entries.")}</pre>
      {#if log}<div class="mcp-actions mcp-end"><CopyButton text={log} label={t("Copy")} caption={t("Copy")} /></div>{/if}
    </div>
  </details>

  {#if !server.module}
    {#if removing}
      <div class="st-confirm">
        <span>{t("Remove “{0}”? Its permissions and sign-in are deleted too.", [server.name])}</span>
        <div class="st-confirm-actions">
          <button class="st-btn st-btn--quiet" type="button" onclick={() => (removing = false)}>{t("Cancel")}</button>
          <button class="st-btn st-btn--danger" type="button" onclick={() => removeServer(id)}>{t("Remove server")}</button>
        </div>
      </div>
    {:else}
      <div class="mcp-actions">
        {#if server.signedIn}<button class="st-btn st-btn--quiet" type="button" onclick={signOut}>{t("Sign out")}</button>{/if}
        <button class="st-btn st-btn--danger" type="button" onclick={() => (removing = true)}>{t("Remove server")}</button>
      </div>
    {/if}
  {/if}
{/if}

<style>
  .about { display: flex; flex-direction: column; align-items: flex-start; gap: 2px; margin-top: -12px; }
  .summary { display: flex; align-items: center; justify-content: space-between; gap: 12px; min-height: 36px; padding: 6px 12px; color: var(--muted); font-size: 12px; list-style: none; cursor: pointer; }
  .summary::-webkit-details-marker { display: none; }
  details[open] > .summary :global(svg) { rotate: 180deg; }
</style>
