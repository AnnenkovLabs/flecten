<script lang="ts">
  import { t } from "../../lib/i18n.svelte";
  import Icon from "../Icon.svelte";

  let {
    diff,
    onClose,
    onEdit,
    back = false,
  }: {
    diff: { path: string; text: string; staged: boolean; truncated?: boolean };
    onClose: () => void;
    onEdit: () => void;
    /** The diff stands in place of the list, so leaving it reads as going back. */
    back?: boolean;
  } = $props();

  type DiffLineKind = "add" | "del" | "hunk" | "meta" | "context";

  /** `body`: inside a hunk, where `---` is a removed line of text and no file header. */
  function classify(line: string, body: boolean): DiffLineKind {
    if (line.startsWith("@@")) return "hunk";
    const header = line.startsWith("+++") || line.startsWith("---");
    if (line.startsWith("diff ") || line.startsWith("index ") || (!body && header)) return "meta";
    if (line.startsWith("+")) return "add";
    if (line.startsWith("-")) return "del";
    return "context";
  }

  const lines = $derived.by(() => {
    let body = false;
    return (diff.text ? diff.text.split("\n") : []).map((text, index) => {
      const kind = classify(text, body);
      if (kind === "hunk") body = true;
      else if (text.startsWith("diff ")) body = false;
      return { id: index, text, kind };
    });
  });
</script>

<section class="git-diff" aria-label={t("Git changes")}>
  <header>
    {#if back}
      <button type="button" aria-label={t("Back")} onclick={onClose} {@attach (node) => node.focus()}>
        <Icon name="back" size={16} />
      </button>
    {/if}
    <span data-tooltip={diff.path}>{diff.path}</span>
    <small>{diff.staged ? t("Staged for commit") : t("Working copy")}</small>
    <button type="button" onclick={onEdit}>{t("Open file")}</button>
    {#if !back}
      <button type="button" aria-label={t("Close Git changes")} onclick={onClose}>
        <Icon name="x" size={14} />
      </button>
    {/if}
  </header>
  {#if diff.truncated}<p class="cut" role="status">{t("Only the first part of this diff is shown.")}</p>{/if}
  <!-- svelte-ignore a11y_no_noninteractive_tabindex (The diff scroll region is keyboard accessible.) -->
  <div class="diff-body" tabindex="0" role="region" aria-label={t("Diff text")}>
    {#if lines.length === 0}
      <p class="empty">{t("No text changes.")}</p>
    {:else}
      {#each lines as line (line.id)}
        <div class={`diff-line is-${line.kind}`}>{line.text || " "}</div>
      {/each}
    {/if}
  </div>
</section>

<style>
  section {
    display: flex;
    flex-direction: column;
    flex: 1;
    min-height: 0;
    min-width: 0;
    container-type: inline-size;
  }
  header {
    display: flex;
    align-items: center;
    gap: 8px;
    padding-inline: 12px 6px;
    min-height: 34px;
    border-bottom: 1px solid var(--line);
    font-size: 12px;
  }
  header span {
    min-width: 0;
    flex: 1;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  small {
    color: var(--muted);
    font-size: 11px;
  }
  button {
    min-width: 28px;
    min-height: 28px;
    padding-inline: 6px;
    border-radius: 4px;
    color: var(--text-2);
  }
  button:hover {
    background: var(--raised);
    color: var(--text);
  }
  .diff-body {
    flex: 1;
    min-height: 0;
    overflow: auto;
    padding-block: 8px 20px;
    font-family: var(--mono);
    font-size: 12.5px;
    line-height: 1.6;
    tab-size: 2;
  }
  .diff-line {
    padding-inline: 16px;
    white-space: pre;
    min-width: max-content;
    color: var(--text-body);
  }
  .diff-line.is-add {
    background: color-mix(in srgb, var(--add) 12%, transparent);
    color: var(--add);
  }
  .diff-line.is-del {
    background: color-mix(in srgb, var(--del) 12%, transparent);
    color: var(--del);
  }
  .diff-line.is-hunk {
    background: var(--surface);
    color: var(--primary);
    padding-block: 4px;
    margin-block: 4px;
  }
  .diff-line.is-meta {
    color: var(--muted);
  }
  .cut {
    margin: 0;
    padding: 6px 16px;
    border-bottom: 1px solid var(--line);
    color: var(--muted);
    font-size: 12px;
  }
  .empty {
    padding: 16px;
    color: var(--muted);
    font-family: var(--font);
  }
  @container (max-width: 600px) {
    small {
      display: none;
    }
  }
</style>
