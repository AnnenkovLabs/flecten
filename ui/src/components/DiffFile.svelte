<script module lang="ts">
  import type { DiffFile as DiffFileType, DiffLine } from "../lib/types";

  export function toggleFoldedHunk(
    folded: Record<number, boolean>,
    index: number,
  ): Record<number, boolean> {
    return { ...folded, [index]: !folded[index] };
  }

  export function hunkStat(lines: DiffLine[]): { add: number; del: number } {
    let add = 0;
    let del = 0;
    for (const line of lines) {
      if (line.kind === "add") add += 1;
      else if (line.kind === "del") del += 1;
    }
    return { add, del };
  }

  export function patchText(file: DiffFileType): string {
    if (file.hunks.length === 0) return "";
    const change = String(file.state);
    const from = change === "A" ? "/dev/null" : `a/${file.path}`;
    const to = change === "D" ? "/dev/null" : `b/${file.path}`;
    const lines = [`--- ${from}`, `+++ ${to}`];
    for (const hunk of file.hunks) {
      lines.push(hunk.header);
      for (const line of hunk.lines) {
        const prefix = line.kind === "add" ? "+" : line.kind === "del" ? "-" : " ";
        lines.push(`${prefix}${line.text}`);
      }
    }
    return `${lines.join("\n")}\n`;
  }
</script>

<script lang="ts">
  import {useLines} from "../lib/lines/store.svelte";
  import { t } from "../lib/i18n.svelte";
  import { splitPath } from "../lib/file-text";
  import { fileViewer } from "../lib/file-viewer.svelte";
  import { expandable } from "../lib/motion";
  import FileTypeBadge from "./FileTypeBadge.svelte";
  import Icon from "./Icon.svelte";
  import CopyButton from "./CopyButton.svelte";

  let { file }: { file: DiffFileType } = $props();
  const lines=useLines();
  let root:HTMLElement;
  function share(anchor:HTMLElement) {
    const selection=window.getSelection();
    const text=selection && !selection.isCollapsed && root.contains(selection.anchorNode) && root.contains(selection.focusNode)?selection.toString():patchText(file);
    lines.share={anchor,context:{kind:"diff",path:file.path,text}};
  }
  let collapsed = $state(false);
  let foldedHunks = $state<Record<number, boolean>>({});

  const id = $props.id();
  const bodyId = `${id}-body`;
  const path = $derived(splitPath(file.path));
  const fileState = $derived(String(file.state));
  const stateLabel = $derived(
    fileState === "A"
      ? t("Added")
      : fileState === "D"
        ? t("Deleted")
        : fileState === "R"
          ? t("Renamed")
          : t("Modified"),
  );
  const stateClass = $derived(
    fileState === "A"
      ? "is-added"
      : fileState === "D"
        ? "is-deleted"
        : fileState === "R"
          ? "is-renamed"
          : "is-modified",
  );
  const hasHunks = $derived(file.hunks.length > 0);

</script>

<article bind:this={root} class="diff-file" class:is-collapsed={collapsed}>
  <header class="diff-head">
    <FileTypeBadge kind={file.kind} />
    <span {id} class="diff-path" data-tooltip={file.path}>
      {#if path.dir}<span class="directory">{path.dir}</span>{/if}<span class="filename">{path.name}</span>
    </span>
    <span class="file-state {stateClass}" data-tooltip={stateLabel}>
      <span aria-hidden="true">{fileState}</span><span class="sr-only">{stateLabel}</span>
    </span>
    <span class="add">+{file.add}</span>
    {#if file.del}
      <span class="del">−{file.del}</span>
    {/if}
    {#if fileState !== "D"}
      <button
        class="head-btn"
        type="button"
        aria-label={t("Open file")}
        aria-describedby={id}
        data-tooltip={t("Open file in the built-in viewer")}
        onclick={() => void fileViewer.open(file.path)}
      >
        <Icon name="file" size={13} />
      </button>
    {/if}
    {#if hasHunks && lines?.list.length}
      <button type="button" class="head-btn" aria-label={t("Send to line")} data-tooltip={t("Send to line")} onmousedown={e=>e.preventDefault()} onclick={e=>share(e.currentTarget)}><Icon name="lines" size={14}/></button>
    {/if}
    <CopyButton text={() => patchText(file)} label={t("Copy file patch")} disabled={!hasHunks} />
    <button
      class="file-toggle"
      type="button"
      aria-label={collapsed ? t("Expand file") : t("Collapse file")}
      aria-expanded={!collapsed}
      aria-controls={bodyId}
      aria-describedby={id}
      data-tooltip={collapsed ? t("Expand file") : t("Collapse file")}
      onclick={() => (collapsed = !collapsed)}
    >
      <span class="file-chevron" class:is-collapsed={collapsed}>
        <Icon name="chevron-down" size={14} />
      </span>
    </button>
  </header>

  <div class="diff-body" id={bodyId} use:expandable={!collapsed}>
    {#if !hasHunks}
      <p class="diff-empty">
        {fileState === "D"
          ? t("File deleted. No text diff available.")
          : t("Binary file or empty change: no text diff available.")}
      </p>
    {:else}
      {#each file.hunks as hunk, index (index)}
        {@const folded = foldedHunks[index] === true}
        {@const stat = hunkStat(hunk.lines)}
        <button
          class="hunk-head"
          class:is-folded={folded}
          type="button"
          aria-expanded={!folded}
          aria-controls={`${bodyId}-hunk-${index}`}
          onclick={() => (foldedHunks = toggleFoldedHunk(foldedHunks, index))}
        >
          <span class="hunk-chevron" class:is-folded={folded}>
            <Icon name="chevron-down" size={12} />
          </span>
          <span class="hunk-title" data-tooltip={hunk.header}>{hunk.header}</span>
          <span class="hunk-stat">
            {#if stat.add}<span class="add">+{stat.add}</span>{/if}
            {#if stat.del}<span class="del">−{stat.del}</span>{/if}
          </span>
        </button>
        <div class="hunk-lines" id={`${bodyId}-hunk-${index}`} use:expandable={!folded}>
          {#each hunk.lines as line, lineIndex (`${index}-${lineIndex}`)}
            <div class="dl {line.kind}">
              <span class="ln">{line.oldLine ?? ""}</span>
              <span class="ln">{line.newLine ?? ""}</span>
              <span class="mark" aria-hidden="true">
                {line.kind === "add" ? "+" : line.kind === "del" ? "−" : " "}
              </span>
              <span class="lt">{line.text}</span>
            </div>
          {/each}
        </div>
      {/each}
    {/if}
  </div>
</article>

<style>
  .diff-file { container: diff / inline-size; }

  .diff-head {
    position: sticky;
    top: 0;
    z-index: 2;
    display: flex;
    align-items: center;
    gap: 6px;
    min-height: max(44px, var(--control-h));
    padding: 4px 8px 4px 16px;
    font-variant-numeric: tabular-nums;
    background: var(--panel);
    color: var(--muted);
    font-size: 12px;
  }

  .diff-path {
    display: flex;
    flex: 1;
    min-width: 0;
    overflow: hidden;
    color: var(--text-2);
    font-family: var(--mono);
    font-size: 12px;
    white-space: nowrap;
    user-select: text;
  }

  .directory, .filename {
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .filename {
    flex: none;
    max-width: 100%;
    color: var(--text);
    font-weight: 500;
  }

  .file-state {
    display: grid;
    place-items: center;
    width: 17px;
    height: 17px;
    flex: none;
    border-radius: 4px;
    font-family: var(--mono);
    font-size: 12px;
    font-weight: 700;
  }

  .file-state.is-modified {
    background: rgba(211, 189, 145, 0.12);
    color: var(--warning);
  }

  .file-state.is-added {
    background: rgba(178, 185, 175, 0.12);
    color: var(--success);
  }

  .file-state.is-deleted {
    background: rgba(226, 162, 162, 0.12);
    color: var(--error);
  }

  .file-state.is-renamed {
    background: rgba(240, 239, 237, 0.08);
    color: var(--text-2);
  }

  .head-btn,
  .file-toggle {
    display: grid;
    place-items: center;
    width: var(--control-h);
    height: var(--control-h);
    flex: none;
    border-radius: calc(7px * var(--round));
    color: var(--muted);
    transition:
      background-color var(--t-touch) var(--ease),
      color var(--t-touch) var(--ease);
  }

  .head-btn:hover,
  .file-toggle:hover {
    background: var(--raised-hover);
    color: var(--text-2);
  }

  .head-btn:focus-visible,
  .file-toggle:focus-visible,
  .hunk-head:focus-visible {
    outline: 2px solid var(--primary);
    outline-offset: 2px;
  }

  .file-chevron,
  .hunk-chevron {
    display: grid;
    place-items: center;
    transition: transform 160ms var(--ease);
  }

  .file-chevron.is-collapsed,
  .hunk-chevron.is-folded {
    transform: rotate(-90deg);
  }

  .diff-body {
    overflow-x: auto;
    overflow-y: clip;
    overscroll-behavior-x: contain;
  }

  .hunk-head {
    display: flex;
    align-items: center;
    gap: 8px;
    width: 100%;
    min-height: max(32px, var(--control-h));
    padding: 4px 14px 4px 10px;
    background: var(--surface);
    color: var(--text-2);
    font-family: var(--mono);
    font-size: 12px;
    text-align: left;
    transition: background-color var(--t-touch) var(--ease);
  }

  .hunk-head:hover {
    background: var(--raised-hover);
  }

  .hunk-title {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .hunk-stat {
    display: flex;
    gap: 6px;
    flex: none;
    font-variant-numeric: tabular-nums;
  }

  .hunk-lines {
    width: max-content;
    min-width: 100%;
  }

  .dl {
    display: grid;
    grid-template-columns: 46px 46px 18px max-content;
    width: max-content;
    min-width: 100%;
    min-height: 21px;
    font-family: var(--mono);
    font-size: calc(var(--code-font-size, 13px) - 0.5px);
    line-height: 1.7;
    tab-size: 2;
  }

  .ln {
    padding-right: 9px;
    color: var(--text-2);
    font-variant-numeric: tabular-nums;
    text-align: right;
    user-select: none;
  }

  .mark {
    color: var(--muted);
    text-align: center;
    user-select: none;
  }

  .lt {
    padding-left: 8px;
    padding-right: 18px;
    color: var(--text-2);
    white-space: pre;
  }

  .dl.add {
    background: rgba(88, 140, 92, 0.1);
  }

  .dl.add .lt {
    color: var(--text);
  }

  .dl.add .mark {
    color: var(--add);
    font-weight: 700;
  }

  .dl.del {
    background: rgba(160, 80, 80, 0.1);
  }

  .dl.del .lt {
    color: var(--text);
  }

  .dl.del .mark {
    color: var(--del);
    font-weight: 700;
  }

  .diff-empty {
    padding: 18px 16px 22px;
    color: var(--muted);
    font-size: 12px;
    line-height: 1.55;
  }

  @container diff (max-width: 510px) {
    .diff-head { flex-wrap: wrap; padding: 10px 10px 6px; }
    .diff-path { flex-basis: calc(100% - 30px); }
    .file-state { margin-inline-end: 2px; }
    .diff-head .head-btn, .diff-head .del + :global(.copy-button) { margin-inline-start: auto; }
    .dl { grid-template-columns: 34px 34px 16px max-content; }
  }

  @media (prefers-reduced-motion: reduce) {
    .file-chevron,
    .hunk-chevron,
    .head-btn,
    .file-toggle,
    .hunk-head {
      transition: none;
    }

  }
</style>
