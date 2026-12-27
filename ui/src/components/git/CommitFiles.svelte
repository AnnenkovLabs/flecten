<script lang="ts">
  import type { GitFile } from "../../../../shared/git";
  import { formatNumber } from "../../lib/format";
  import { t } from "../../lib/i18n.svelte";

  interface Props {
    files: GitFile[];
    truncated: boolean;
    /** Paths the person unchecked. */
    excluded: string[];
  }

  let { files, truncated, excluded = $bindable() }: Props = $props();

  const MARKS: Record<GitFile["state"], { letter: string; color: string }> = {
    added: { letter: "A", color: "var(--add)" },
    modified: { letter: "M", color: "var(--warning)" },
    deleted: { letter: "D", color: "var(--del)" },
    renamed: { letter: "R", color: "var(--text-2)" },
    conflicted: { letter: "!", color: "var(--error)" },
  };

  const unchecked = $derived(new Set(excluded));
  const chosen = $derived(files.filter((file) => !unchecked.has(file.path)).length);

  function stateName(state: GitFile["state"]): string {
    if (state === "added") return t("Added");
    if (state === "modified") return t("Modified");
    if (state === "deleted") return t("Deleted");
    if (state === "renamed") return t("Renamed");
    return t("Conflicts");
  }

  function folder(path: string): string {
    return path.slice(0, path.lastIndexOf("/") + 1);
  }

  function toggle(path: string, on: boolean): void {
    excluded = on ? excluded.filter((other) => other !== path) : [...excluded, path];
  }
</script>

<div class="git-files">
  <label class="git-file git-files-head">
    <input
      type="checkbox"
      checked={chosen === files.length}
      indeterminate={chosen > 0 && chosen < files.length}
      onchange={(event) => (excluded = event.currentTarget.checked ? [] : files.map((file) => file.path))}
    />
    <span class="git-files-all">{t("Select all")}</span>
    <span class="git-files-count">{t("{0} of {1} files", [formatNumber(chosen), formatNumber(files.length)])}</span>
  </label>
  <ul>
    {#each files as file (file.path)}
      <li>
        <label class="git-file" data-tooltip={file.original ? `${file.original} → ${file.path}` : file.path}>
          <input
            type="checkbox"
            checked={!unchecked.has(file.path)}
            onchange={(event) => toggle(file.path, event.currentTarget.checked)}
          />
          <span class="git-state" style:color={MARKS[file.state].color} aria-hidden="true">{MARKS[file.state].letter}</span>
          <span class="sr-only">{stateName(file.state)}</span>
          <span class="git-path">
            {#if folder(file.path)}<span class="git-folder"><bdi>{folder(file.path)}</bdi></span>{/if}
            <span class="git-file-name">{file.path.slice(folder(file.path).length)}</span>
          </span>
          {#if file.partial}
            {@const whole = t("Partly staged. The commit takes the whole file.")}
            <span class="git-state git-partial" data-tooltip={whole} aria-hidden="true">◐</span>
            <span class="sr-only">{whole}</span>
          {/if}
          <span class="git-lines add">{file.insertions ? `+${formatNumber(file.insertions)}` : ""}</span>
          <span class="git-lines del">{file.deletions ? `−${formatNumber(file.deletions)}` : ""}</span>
        </label>
      </li>
    {/each}
  </ul>
  {#if truncated}
    <p>{t("Only the first {0} files are listed", [formatNumber(files.length)])} {excluded.length ? t("Files that are not listed stay uncommitted.") : ""}</p>
  {/if}
</div>

<style>
  .git-files {
    min-width: 0;
  }

  .git-file {
    display: flex;
    align-items: center;
    gap: 8px;
    min-height: var(--control-sm-h);
    font-size: 13px;
    cursor: pointer;
  }

  .git-file input {
    flex: none;
    margin: 0;
    accent-color: var(--primary);
  }

  .git-files-head {
    margin-block-end: var(--space-2);
    color: var(--text-2);
    font-size: 12px;
  }

  .git-files-all {
    flex: 1;
  }

  .git-files-count,
  .git-lines {
    font-variant-numeric: tabular-nums;
  }

  ul {
    max-height: calc(9 * var(--control-sm-h));
    margin: 0;
    padding: 0;
    overflow-y: auto;
    overscroll-behavior: contain;
    list-style: none;
  }

  .git-state {
    width: 10px;
    flex: none;
    font-size: 11px;
    text-align: center;
  }

  .git-partial {
    color: var(--muted);
  }

  .git-path {
    display: flex;
    flex: 1;
    min-width: 0;
    white-space: nowrap;
  }

  /* The folder gives way first and loses its start, so the nearest part stays. */
  .git-folder {
    flex: 0 100 auto;
    min-width: 0;
    overflow: hidden;
    direction: rtl;
    color: var(--muted);
    text-overflow: ellipsis;
  }

  .git-file-name {
    overflow: hidden;
    color: var(--text);
    text-overflow: ellipsis;
  }

  .git-lines {
    min-width: 4ch;
    flex: none;
    font-size: 12px;
    text-align: end;
  }

  p {
    margin: 6px 0 0;
    color: var(--muted);
    font-size: 12px;
  }
</style>
