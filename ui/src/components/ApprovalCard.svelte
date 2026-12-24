<script lang="ts">
  import { t } from "../lib/i18n.svelte";
  import { approvalActionTitle, approvalScopePaths, approvalSessionLabel } from "../lib/permissions";
  import { githubApprovalTitle } from "../lib/lines/github-approval";
  import { mcpCall, mcpLabel } from "../lib/mcp/app-names";
  import { setAccess } from "../lib/mcp/servers.svelte";
  import { extensions } from "../lib/settings/extensions.svelte";
  import { answerApproval, type ApprovalChoice } from "../lib/run/intents";
  import type { ApprovalItem } from "../lib/types";
  import Icon from "./Icon.svelte";
  import McpApproval from "./mcp/McpApproval.svelte";

  let { item, docked = false }: { item: ApprovalItem; docked?: boolean } = $props();

  const approval = $derived(item.approval);
  const projectTrust = $derived(approval.risks?.some((risk) => risk.id === "project-trust") === true);
  const github = $derived(githubApprovalTitle(approval));
  const mcp = $derived(approval.action === "mcp" ? mcpCall(approval.tool) : undefined);
  const pending = $derived(item.state === "pending");
  const folderAccess = $derived(approval.action === "external_path");
  const folderGrant = $derived(folderAccess && !approval.humanOnly);
  let now = $state(Date.now());
  let remember = $state(false);
  let feedback = $state("");
  const disabled = $derived(!pending || !!item.resolving || now >= approval.expiresAt);

  $effect(() => {
    if (!pending) return;
    const timer = setInterval(() => (now = Date.now()), 1000);
    return () => clearInterval(timer);
  });

  const left = $derived(Math.max(0, Math.ceil((approval.expiresAt - now) / 1000)));
  const leftLabel = $derived(
    left >= 60 ? t("{0} min {1} s", [Math.floor(left / 60), String(left % 60).padStart(2, "0")]) : t("{0} sec", [left]),
  );
  const outcome = $derived.by(() => {
    if (item.state === "allow_once") return projectTrust ? t("Project trusted") : t("Allowed once");
    if (item.state === "allow_session") return t("Allowed for this chat");
    if (item.by === "policy") return t("Permission changed: call denied");
    if (item.by === "persistence") return t("Rule could not be saved: call denied");
    if (item.state === "allow_always") return t("Allowed and saved");
    if (item.by === "timeout") return t("No response: call denied");
    if (item.by === "aborted") return t("Run stopped");
    return t("Denied");
  });

  function choose(choice: ApprovalChoice): void {
    if (!disabled) answerApproval(item.sessionId, approval.id, choice, feedback || undefined);
  }

  /** A saved rule of an approval covers these exact arguments only; the tool's own access covers the tool. */
  async function allowTool(): Promise<void> {
    const server = extensions.mcp?.servers.find((entry) => entry.id === mcp?.server);
    if (disabled || !server || !mcp) return;
    await setAccess(server, [mcp.tool], "allow");
    if (!extensions.error) choose("allow_once");
  }
</script>

<section
  class="approval feedback-surface"
  data-feedback={pending ? "warn" : "neutral"}
  class:is-docked={docked}
  class:is-settled={!pending}
  class:is-denied={item.state === "deny"}
  aria-label={t("Permission: {0}", [mcp ? mcpLabel(mcp) : approval.tool])}
>
  <header class="approval-head">
    <Icon name="key" size={15} />
    <span class="approval-title" role="status">{pending ? projectTrust ? t("Trust project?") : (mcp ? t("{0} wants to: {1}", [mcp.serverName, mcp.title]) : (github ?? approvalActionTitle(approval.action))) : outcome}</span>
  </header>
  <div class="approval-body">
  {#if folderAccess}
    <p class="approval-reason">{t("Folder access covers the displayed paths and their subfolders.")}</p>
    {#each approvalScopePaths(approval) as path}<code class="approval-target">{path}</code>{/each}
    <p class="approval-reason">{t("Access is shared with agents in this chat.")}</p>
  {:else}
    {#if item.explanation}<p class="approval-explanation">{item.explanation}</p>{/if}
    {#if mcp}
      <McpApproval call={mcp} args={approval.arguments} />
    {:else}
      <code class="approval-target">{approval.target || approval.tool}</code>
    {/if}
  {/if}
  {#if projectTrust}
    <p class="approval-reason">{t("Configured modules, MCP servers and hooks can run with your account permissions.")}</p>
  {:else if approval.risks && approval.risks.length > 0 && !github}
    <ul class="approval-risks" aria-label={t("Risks")}>
      {#each approval.risks as risk (risk.id)}
        <li><strong>{risk.label}</strong></li>
      {/each}
    </ul>
  {/if}
  <details class="approval-reason approval-details feedback-details">
    <summary><Icon name="chevron-right" size={13} />{t("Details")}</summary>
    {#if approval.cwd}<p><strong>{t("Working directory")}</strong> <code>{approval.cwd}</code></p>{/if}
    {#if approval.actor}<p>{t("Subagent")}: {approval.actor}</p>{/if}
    {#if approval.requestReason}<p>{approval.requestReason}</p>{/if}
    {#if approval.reason}<p>{approval.reason}</p>{/if}
    {#if approval.humanOnly && !projectTrust}<p>{t("Human approval required every time")}</p>{/if}
    {#if mcp}<p>{t("Tool: {0}", [approval.tool])}</p>{/if}
    {#if approval.arguments?.length && !mcp}<details><summary>{t("Arguments")}</summary>{#each approval.arguments as argument}<strong>{argument.name}</strong><code class="approval-target">{argument.value}</code>{/each}</details>{/if}
    {#if approval.paths?.length}<details><summary>{t("Affected paths")}</summary>{#each approval.paths as path}<div><code>{path}</code></div>{/each}</details>{/if}
    {#each approval.risks ?? [] as risk}{#if risk.id !== "project-trust"}<p>{risk.label}: {risk.detail}</p>{/if}{/each}
    {#if pending}<p data-tooltip={t("Without a response, the call will be denied")}>{leftLabel}</p>{/if}
  </details>
  <div role="status" aria-live="polite" class="approval-reason">
    {#if item.resolving}{t("Applying decision…")}{:else if pending && disabled}{t("Expired: waiting for confirmation")}{/if}
  </div>
  {#if item.error}<p class="approval-reason" role="alert">{item.error}</p>{/if}
  </div>
  {#if pending}
    <div class="approval-actions">
      <button class="st-btn st-btn--primary" type="button" {disabled} onclick={() => choose(folderGrant ? "allow_session" : "allow_once")}>{projectTrust ? t("Trust and continue") : folderGrant ? t("For this chat") : t("Allow once")}</button>
      {#if folderGrant}
        <button class="st-btn" type="button" {disabled} onclick={() => choose("allow_once")}>{t("Allow once")}</button>
        <button class="st-btn" type="button" {disabled} onclick={() => choose("allow_always")}>{t("Remember folder access")}</button>
      {/if}
      <button class="st-btn st-btn--danger" type="button" {disabled} onclick={() => choose("deny")}>{t("Deny")}</button>
      <details class="approval-more">
        <summary class="st-btn st-btn--quiet">{t("More options")}</summary>
        <div class="approval-extra">
          {#if !approval.humanOnly && !folderAccess}
            <div class="approval-actions">
                <button class="st-btn" type="button" {disabled} onclick={() => choose("allow_session")}>{approvalSessionLabel(approval.action)}</button>
                {#if mcp}
                  <button class="st-btn" type="button" {disabled} onclick={() => void allowTool()}>{t("Always allow this tool")}</button>
                {:else}
                  <button class="st-btn" type="button" {disabled} onclick={() => remember = !remember}>{t("Remember…")}</button>
                {/if}
            </div>
            {#if remember}
              <p class="approval-reason">{t("Only identical arguments, paths and working directory will match. You can revoke this rule in Access settings.")}</p>
              <code class="approval-target">{approval.cwd}</code>
              <button class="st-btn" type="button" {disabled} onclick={() => choose("allow_always")}>{t("Save exact rule")}</button>
            {/if}
          {/if}
          <label class="approval-reason">{t("Add a note (optional)")}<textarea class="st-input" maxlength="10000" aria-label={t("Feedback for the agent")} bind:value={feedback} {disabled}></textarea></label>
        </div>
      </details>
    </div>
  {/if}
</section>

<style>
  .approval {
    max-width: none;
    margin-top: 16px;
    padding: 12px 14px;
    transition: background-color var(--t-touch) var(--ease), border-color var(--t-touch) var(--ease);
  }

  .approval.is-docked {
    display: flex;
    flex-direction: column;
    max-width: none;
    max-height: 42dvh;
    margin-top: 0;
  }
  .is-docked .approval-body { min-height: 0; overflow-y: auto; overscroll-behavior: contain; scroll-padding: 8px; }
  .is-docked .approval-head, .is-docked .approval-actions { flex: none; }
  .is-docked .approval-extra { max-height: 22dvh; overflow-y: auto; }

  .approval-head {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px;
    color: var(--warning);
    font-size: 13px;
    font-weight: 600;
  }

  .approval.is-settled .approval-head {
    color: var(--text-2);
  }

  .approval-title {
    flex: 1;
    min-width: 0;
    text-wrap: balance;
    overflow-wrap: anywhere;
  }

  .approval.is-denied .approval-title {
    color: var(--error);
  }

  .approval-explanation {
    margin: 8px 0 0;
    color: var(--text);
    font-size: 13px;
    font-weight: 500;
    line-height: 1.4;
  }

  .approval-target {
    display: block;
    max-height: 120px;
    margin-top: 8px;
    padding: 8px 10px;
    overflow: auto;
    border-radius: calc(8px * var(--round));
    background: rgba(0, 0, 0, 0.22);
    box-shadow: inset 0 1px 2px rgba(0, 0, 0, 0.2);
    color: var(--text);
    font-size: 12px;
    line-height: 1.5;
    overflow-wrap: anywhere;
    white-space: pre-wrap;
  }

  .approval-reason,
  .approval-risks {
    margin: 8px 0 0;
    color: var(--text-2);
    font-size: 12.5px;
    line-height: 1.55;
    text-wrap: pretty;
    overflow-wrap: anywhere;
  }

  .approval-reason p { margin: 4px 0; }

  .approval-risks {
    padding-left: 18px;
  }

  .approval-risks strong {
    color: var(--warning);
    font-weight: 600;
  }

  .approval-actions {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
    margin-top: 12px;
  }

  .approval-more[open] { flex-basis: 100%; }
  .approval-more summary { cursor: pointer; width: fit-content; }
  .approval-extra { display: grid; gap: 8px; }
  .approval-extra label { display: grid; gap: 6px; }

</style>
