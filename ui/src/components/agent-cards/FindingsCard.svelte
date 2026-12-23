<script lang="ts">
  import type { AgentCard } from "../../../../shared/agent-cards";
  import { bySeverity } from "../../lib/agent-cards/state";
  import { fileViewer } from "../../lib/file-viewer.svelte";
  import { t } from "../../lib/i18n.svelte";
  import { severityLabel } from "../../lib/review/labels";
  import Icon from "../Icon.svelte";
  import "./cards.css";

  let { card }: { card: Extract<AgentCard, { kind: "findings_card" }> } = $props();
  const findings = $derived(bySeverity(card.findings));
</script>

<section class="agent-card feedback-surface" data-feedback="neutral" aria-label={t("Review findings")}>
  <div class="agent-row">
    <span class="agent-icon" aria-hidden="true"><Icon name="search" size={18} /></span>
    <p class="agent-text agent-title">{t("Review findings")}</p>
  </div>
  <ul class="findings">
    {#each findings as finding, index (index)}
      <li>
        <p class="agent-title">
          <span class="severity is-{finding.severity}">{severityLabel(finding.severity)}</span>
          {finding.summary}
        </p>
        <button class="location" type="button" onclick={() => void fileViewer.open(finding.file, finding.line)}>{finding.file}:{finding.line}</button>
        <p class="agent-meta failure">{finding.failure}</p>
      </li>
    {/each}
  </ul>
</section>

<style>
  /* Findings start on the title's axis, past the icon. */
  ul.findings.findings {
    padding-inline-start: calc(40px + var(--space-3));
  }

  .severity {
    margin-inline-end: var(--space-1);
    color: var(--text-2);
    font-size: 12px;
  }

  .severity.is-critical,
  .severity.is-high {
    color: var(--error);
  }

  .severity.is-medium {
    color: var(--warning);
  }

  .location {
    max-width: 100%;
    min-height: 28px;
    padding: 0;
    border-radius: calc(4px * var(--round));
    color: var(--text-2);
    font-family: var(--mono);
    font-size: 12px;
    text-align: start;
    overflow-wrap: anywhere;
  }

  .location:hover {
    color: var(--text);
    text-decoration: underline;
  }

  .location:focus-visible {
    outline: 2px solid var(--primary);
    outline-offset: 1px;
  }

  .failure {
    white-space: pre-wrap;
  }
</style>
