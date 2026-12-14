<script lang="ts">
  import { i18n, t } from "../lib/i18n.svelte";
  import { formatBytes } from "../lib/composer/queue";
  import { countLabel } from "../lib/format";
  import type { Checkpoints } from "../lib/run/checkpoints.svelte";
  import type { AgentCheckpoint, AgentInfo } from "../lib/types";
  import Dialog from "./Dialog.svelte";
  import Icon from "./Icon.svelte";
  import WorkspaceEmpty from "./WorkspaceEmpty.svelte";

  interface Props {
    checkpoints: AgentCheckpoint[];
    status: Checkpoints["status"];
    shell?: AgentInfo["shellCheckpoints"] | undefined;
    onRestore: (id: string, target: "before" | "after") => void;
    onRefresh: () => void;
  }

  let { checkpoints, status, shell, onRestore, onRefresh }: Props = $props();

  const SHELL_STATE = $derived({
    ready: t("Shell commands are also rolled back"),
    indexing: t("Preparing shell command snapshots…"),
    off: t("Shell command snapshots are off"),
    unavailable: t("Shell command snapshots are unavailable"),
  } as const);

  let pending = $state.raw<{ checkpoint: AgentCheckpoint; target: "before" | "after" } | null>(null);
  const selected = $derived(pending && checkpoints.includes(pending.checkpoint) ? pending.checkpoint : null);

  function confirmRestore(): void {
    if (!pending || !selected || status !== "ready") return;
    onRestore(selected.id, pending.target);
    pending = null;
  }

  function timeOf(iso: string): string {
    const date = new Date(iso);
    if (Number.isNaN(date.getTime())) return iso;
    return date.toLocaleString(i18n.locale, { day: "numeric", month: "short", hour: "2-digit", minute: "2-digit" });
  }
</script>

<div class="history">
  <div class="history-head">
    {#if shell}
      <span class="shell-state" data-tooltip={shell.reason}>
        <Icon name={shell.state === "ready" ? "check" : "terminal"} size={15} />
        {SHELL_STATE[shell.state]}
      </span>
    {/if}
    <button class="st-icon-btn" type="button"
      aria-label={t("Refresh history")} data-tooltip={t("Refresh history")}
      aria-disabled={status === "loading"}
      onclick={() => { if (status !== "loading") onRefresh(); }}
    >
      <Icon name="refresh" size={15} />
    </button>
  </div>

  {#if status === "error"}
    <p class="history-status is-error" role="alert">{t("Could not load snapshots. Refresh history to try again.")}</p>
  {:else if status === "loading"}
    <p class="history-status" class:sr-only={checkpoints.length > 0} role="status">{t("Loading snapshots…")}</p>
  {/if}

  {#if checkpoints.length === 0}
    {#if status === "ready"}
      <WorkspaceEmpty icon="layers" title={t("No snapshots yet")}
        description={t("Snapshots let you restore files before or after an edit.")} />
    {/if}
  {:else}
    <div class="list" aria-busy={status === "loading"}>
      {#each checkpoints as checkpoint (checkpoint.id)}
        <article class="checkpoint">
          <div class="checkpoint-main">
            <span class="checkpoint-label" dir="auto">{checkpoint.label}</span>
            {#if checkpoint.command && checkpoint.command !== checkpoint.label}
              <code class="checkpoint-command">{checkpoint.command}</code>
            {/if}
            <span class="checkpoint-meta">
              <time datetime={checkpoint.createdAt}>{timeOf(checkpoint.createdAt)}</time> ·
              {countLabel(checkpoint.files.length, "file")} · {formatBytes(checkpoint.bytes)} · {checkpoint.tool}
            </span>
            {#if checkpoint.gap}
              <span class="checkpoint-gap" data-tooltip={checkpoint.gap.reason}>
                {t("Not included in the snapshot: {0}, {1}", [countLabel(checkpoint.gap.files, "file"), formatBytes(checkpoint.gap.bytes)])}
              </span>
            {/if}
          </div>
          <div class="checkpoint-actions">
            <button
              class="st-btn st-btn--quiet"
              type="button"
              aria-haspopup="dialog"
              disabled={status !== "ready"}
              data-tooltip={t("Restore files to their state before this action")}
              onclick={() => pending = { checkpoint, target: "before" }}
            ><Icon name="undo" size={14} />{t("Roll back")}</button>
            {#if checkpoint.finalizedAt}
              <button
                class="st-btn st-btn--quiet"
                type="button"
                aria-haspopup="dialog"
                disabled={status !== "ready"}
                data-tooltip={t("Restore the state after this action")}
                onclick={() => pending = { checkpoint, target: "after" }}
              ><Icon name="redo" size={14} />{t("Restore")}</button>
            {/if}
          </div>
        </article>
      {/each}
    </div>
  {/if}

  {#if selected && pending}
    {@const before = pending.target === "before"}
    <Dialog title={before ? t("Restore files to before the action?") : t("Restore files to after the action?")}
      description={selected.command || selected.label} onDismiss={() => pending = null}>
      {#snippet actions()}
        <button class="st-btn st-btn--quiet" type="button" onclick={() => pending = null}>{t("Cancel")}</button>
        <button class="st-btn st-btn--danger" type="button" disabled={status !== "ready"} onclick={confirmRestore}>
          {before ? t("Roll back") : t("Restore")}
        </button>
      {/snippet}
    </Dialog>
  {/if}
</div>

<style>
  .history {
    min-width: 0;
    padding: 0 16px 24px;
    container: history / inline-size;
  }

  .history-head,
  .shell-state,
  .checkpoint-actions {
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .history-head {
    justify-content: flex-end;
    min-height: 44px;
  }

  .history-head [aria-disabled="true"] { opacity: 0.55; cursor: progress; }
  .shell-state, .history-status, .checkpoint-meta, .checkpoint-gap {
    overflow-wrap: anywhere;
    color: var(--muted);
    font-size: 12px;
    line-height: 1.5;
  }

  .shell-state { flex: 1; min-width: 0; }
  .history-status:not(.sr-only) { margin: 0; padding: 16px 0; font-size: 14px; }
  .history-status.is-error { color: var(--error); }

  .checkpoint {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto;
    align-items: center;
    gap: 12px 20px;
    padding: 16px 0;
    border-top: 1px solid var(--line);
  }

  .checkpoint-main {
    display: grid;
    gap: 4px;
    min-width: 0;
    overflow-wrap: anywhere;
    user-select: text;
  }

  .checkpoint-label {
    color: var(--text);
    font-size: 14px;
    font-weight: 500;
    line-height: 1.45;
  }

  .checkpoint-command {
    white-space: pre-wrap;
    color: var(--text-body);
    font-family: var(--mono);
    font-size: 12px;
    line-height: 1.5;
  }

  .checkpoint-meta { font-variant-numeric: tabular-nums; }
  .checkpoint-gap { color: var(--warning); }
  .checkpoint-actions { flex-wrap: wrap; justify-content: flex-end; }

  @container history (max-width: 590px) {
    .checkpoint { grid-template-columns: minmax(0, 1fr); }
    .checkpoint-actions { justify-content: flex-start; }
  }
</style>
