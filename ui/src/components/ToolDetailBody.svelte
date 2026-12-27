<script lang="ts">
  import { parseRecommendedLabel } from "../../../shared/question";
  import { fileViewer } from "../lib/file-viewer.svelte";
  import { t } from "../lib/i18n.svelte";
  import { extractTodoEntries } from "../lib/run/todos";
  import type { DiffHunk, PatchFileEntry, RunAction } from "../lib/types";
  import CopyButton from "./CopyButton.svelte";
  import Icon from "./Icon.svelte";

  interface Props {
    action: RunAction;
    onRendered?: (handled: boolean) => void;
  }

  let { action }: Props = $props();

  const detail = $derived(action.detail);
  const data = $derived(
    detail?.resultData && typeof detail.resultData === "object"
      ? (detail.resultData as Record<string, unknown>)
      : undefined,
  );
  const output = $derived(detail?.output ?? "");
  const patchFiles = $derived<PatchFileEntry[]>(detail?.patchFiles ?? []);
  const diagnostics = $derived.by(() => {
    const raw = data?.diagnostics;
    if (!Array.isArray(raw)) return [];
    return raw.filter((item): item is Record<string, unknown> => typeof item === "object" && item !== null);
  });

  const webResults = $derived.by(() => {
    if (data?.kind !== "web_search" || !Array.isArray(data.results)) return [];
    return data.results.filter(
      (item): item is { title: string; url: string; snippet?: string } =>
        typeof item === "object" && item !== null && typeof (item as { url?: unknown }).url === "string",
    );
  });

  const questionQA = $derived.by(() => {
    if (data?.kind !== "question" || !Array.isArray(data.questions)) return [];
    const answers = Array.isArray(data.answers) ? data.answers : [];
    const byId = new Map<string, { values?: string[]; customText?: string }>();
    for (const ans of answers) {
      if (typeof ans === "object" && ans !== null && typeof (ans as { id?: unknown }).id === "string") {
        byId.set((ans as { id: string }).id, ans as { values?: string[]; customText?: string });
      }
    }
    return data.questions
      .filter((q): q is { id: string; header?: string; question: string } => typeof q === "object" && q !== null)
      .map((q) => {
        const ans = byId.get(q.id);
        const pills: string[] = [];
        for (const v of ans?.values ?? []) {
          const clean = parseRecommendedLabel(v).text.trim();
          if (clean) pills.push(clean);
        }
        if (ans?.customText?.trim() && !pills.includes(ans.customText.trim())) {
          pills.push(ans.customText.trim());
        }
        return { header: q.header ?? "", question: q.question, pills };
      });
  });

  const todoEntries = $derived(action.tool === "todo" ? (extractTodoEntries(data) ?? []) : []);

  const doneView = $derived.by(() => {
    if (data?.kind !== "done" || typeof data.summary !== "string") return undefined;
    const evidence = Array.isArray(data.evidence)
      ? data.evidence.filter((e): e is string => typeof e === "string")
      : [];
    return { summary: data.summary, evidence };
  });

  const lspLocations = $derived.by(() => {
    if (data?.kind !== "lsp" || !Array.isArray(data.locations)) return [];
    return data.locations.filter(
      (loc): loc is { path: string; line: number; column: number } =>
        typeof loc === "object" && loc !== null && typeof (loc as { path?: unknown }).path === "string",
    );
  });

  const lspSymbols = $derived.by(() => {
    if (data?.kind !== "lsp" || !Array.isArray(data.symbols)) return [];
    return data.symbols.filter(
      (sym): sym is { name: string; detail?: string; path?: string; line: number; column: number; depth?: number } =>
        typeof sym === "object" && sym !== null && typeof (sym as { name?: unknown }).name === "string",
    );
  });

  const globPaths = $derived.by(() => {
    if (action.tool !== "glob" || !output || output.startsWith("No files")) return [];
    return output
      .split("\n")
      .map((line) => line.trim())
      .filter((line) => line.length > 0 && !line.startsWith("["))
      .slice(0, 80);
  });

  function hostOf(raw: string): string {
    try {
      return new URL(raw).hostname;
    } catch {
      return raw;
    }
  }

  function formatHunks(hunks: DiffHunk[]): string {
    return hunks
      .map((hunk) =>
        [
          hunk.header,
          ...hunk.lines.map((line) => `${line.kind === "add" ? "+" : line.kind === "del" ? "-" : " "}${line.text}`),
        ].join("\n"),
      )
      .join("\n");
  }
</script>

{#if patchFiles.length > 0}
  <div class="patch-files">
    {#each patchFiles as file (`${file.state}:${file.path}`)}
      <section class="patch-card">
        <header class="patch-card-head">
          <span class="state-badge state-{file.state.toLowerCase()}">{file.state}</span>
          {#if file.state !== "D"}
            <button
              class="file-btn"
              type="button"
              onclick={() => void fileViewer.open(file.path)}
            >{file.from ? `${file.from} -> ${file.path}` : file.path}</button>
          {:else}
            <span class="file-deleted">{file.path}</span>
          {/if}
          <span class="patch-stats">
            {#if file.add > 0}<span class="add">+{file.add}</span>{/if}
            {#if file.del > 0}<span class="del">−{file.del}</span>{/if}
          </span>
          {#if file.hunks.length > 0}
            <CopyButton text={formatHunks(file.hunks)} label={t("Copy patch")} caption={t("Copy")} />
          {/if}
        </header>
        {#if file.hunks.length > 0}
          <div class="patch scroll">
            {#each file.hunks as hunk, hIdx (hIdx)}
              <div class="hunk">{hunk.header}</div>
              {#each hunk.lines as line, lIdx (lIdx)}
                <div class="line" class:add={line.kind === "add"} class:del={line.kind === "del"}><span
                    class="mark">{line.kind === "add" ? "+" : line.kind === "del" ? "−" : " "}</span>{line.text}</div>
              {/each}
            {/each}
          </div>
        {/if}
      </section>
    {/each}
  </div>
{:else if questionQA.length > 0}
  <div class="qa-list">
    {#each questionQA as qa, idx (idx)}
      <div class="qa-row">
        <div class="qa-q">
          {#if qa.header}<span class="qa-head">{qa.header}</span>{/if}
          <span class="qa-prompt">{qa.question}</span>
        </div>
        <div class="qa-answers">
          {#if qa.pills.length > 0}
            {#each qa.pills as pill (pill)}<span class="qa-pill">{pill}</span>{/each}
          {:else if data?.status === "pending" && data?.background === true}
            <span class="qa-empty">{t("Asked in background")}</span>
          {:else}
            <span class="qa-empty">{t("No answer")}</span>
          {/if}
        </div>
      </div>
    {/each}
  </div>
{:else if todoEntries.length > 0}
  <ul class="mini-todo">
    {#each todoEntries as entry, idx (`${idx}:${entry.content}`)}
      <li class="mini-todo-row" class:is-done={entry.status === "completed" || entry.status === "cancelled"} class:is-active={entry.status === "in_progress"}>
        <span class="mini-mark" aria-hidden="true">
          {#if entry.status === "completed"}<Icon name="check" size={11} stroke={2.2} />{:else if entry.status === "in_progress"}●{:else if entry.status === "cancelled"}-{:else}○{/if}
        </span>
        <span>{entry.content}</span>
      </li>
    {/each}
  </ul>
{:else if webResults.length > 0 || typeof data?.answer === "string"}
  {#if typeof data?.answer === "string" && data.answer.trim().length > 0}
    <p class="web-answer">{data.answer.trim()}</p>
  {/if}
  {#if webResults.length > 0}
    <ul class="web-list">
      {#each webResults as item, idx (`${idx}:${item.url}`)}
        <li class="web-row">
          <div class="web-top">
            <a class="web-link" href={item.url} target="_blank" rel="noreferrer">{item.title || item.url}</a>
            <span class="web-host">{hostOf(item.url)}</span>
          </div>
          {#if item.snippet}<p class="web-snippet">{item.snippet}</p>{/if}
        </li>
      {/each}
    </ul>
  {/if}
{:else if lspLocations.length > 0}
  <ul class="loc-list">
    {#each lspLocations as loc, idx (`${idx}:${loc.path}:${loc.line}:${loc.column}`)}
      <li>
        <button class="file-btn" type="button" onclick={() => void fileViewer.open(loc.path, loc.line)}>
          {loc.path}:{loc.line}:{loc.column}
        </button>
      </li>
    {/each}
  </ul>
{:else if lspSymbols.length > 0}
  <ul class="loc-list">
    {#each lspSymbols as sym, idx (`${idx}:${sym.name}:${sym.line}`)}
      <li style:padding-left={`${(sym.depth ?? 0) * 12}px`}>
        <button
          class="file-btn"
          type="button"
          onclick={() => void fileViewer.open(sym.path ?? detail?.file ?? "", sym.line)}
        >
          <span class="sym-name">{sym.name}</span>
          {#if sym.detail}<span class="sym-detail">{sym.detail}</span>{/if}
          <span class="sym-pos">L{sym.line}</span>
        </button>
      </li>
    {/each}
  </ul>
{:else if globPaths.length > 0}
  <div class="glob-list scroll">
    {#each globPaths as filePath (filePath)}
      {#if !filePath.endsWith("/")}
        <button class="glob-chip" type="button" onclick={() => void fileViewer.open(filePath)}>{filePath}</button>
      {:else}
        <span class="glob-dir">{filePath}</span>
      {/if}
    {/each}
  </div>
{:else if doneView}
  <div class="done-box">
    <p class="done-summary">{doneView.summary}</p>
    {#if doneView.evidence.length > 0}
      <ul class="done-evidence">
        {#each doneView.evidence as item, idx (idx)}<li>{item}</li>{/each}
      </ul>
    {/if}
  </div>
{/if}

{#if diagnostics.length > 0}
  <section class="diag-list" aria-label={t("Diagnostics")}>
    {#each diagnostics as diag, idx (idx)}
      {@const sev = typeof diag.severity === "string" ? diag.severity : "error"}
      {@const path = typeof diag.path === "string" ? diag.path : typeof diag.file === "string" ? diag.file : detail?.file ?? ""}
      {@const line = typeof diag.line === "number" ? diag.line : 1}
      {@const col = typeof diag.column === "number" ? diag.column : 1}
      <div class="diag-row" class:is-warn={sev === "warning"}>
        <span class="diag-sev">{sev}</span>
        {#if path}
          <button class="file-btn diag-loc" type="button" onclick={() => void fileViewer.open(path, line)}>
            {path}:{line}:{col}
          </button>
        {/if}
        <span class="diag-msg">{typeof diag.message === "string" ? diag.message : ""}</span>
      </div>
    {/each}
  </section>
{/if}

<style>
  .patch-files { display: grid; gap: 8px; }
  .patch-card { display: grid; gap: 4px; min-width: 0; }
  .patch-card-head { display: flex; flex-wrap: wrap; align-items: center; gap: 6px; font-size: 12px; }
  .state-badge { display: inline-grid; place-items: center; width: 18px; height: 18px; border-radius: 4px; font-size: 11px; font-weight: 600; background: color-mix(in srgb, var(--text) 6%, transparent); color: var(--text-2); }
  .state-a { color: var(--add); background: rgba(151, 206, 166, 0.12); }
  .state-d { color: var(--del); background: rgba(226, 162, 162, 0.12); }
  .state-r { color: var(--primary); background: color-mix(in srgb, var(--primary) 14%, transparent); }
  .file-btn { color: var(--text-2); font-size: 12px; text-align: left; text-decoration: underline; text-decoration-color: color-mix(in srgb, var(--text) 20%, transparent); text-underline-offset: 3px; }
  .file-btn:hover { color: var(--text); text-decoration-color: currentColor; }
  .file-deleted { color: var(--muted); font-size: 12px; text-decoration: line-through; }
  .patch-stats { display: inline-flex; gap: 4px; margin-left: auto; font-variant-numeric: tabular-nums; font-size: 12px; }
  .add { color: var(--add); }
  .del { color: var(--del); }
  .patch { padding: 6px 0; border-radius: calc(8px * var(--round)); background: color-mix(in srgb, var(--text) 3.5%, transparent); box-shadow: inset 0 1px 0 rgba(240, 239, 237, 0.04); font-family: var(--mono); font-size: 12px; line-height: 1.5; }
  .scroll { max-height: 240px; overflow: auto; overscroll-behavior: contain; }
  .hunk { padding: 2px 10px; color: var(--muted); white-space: pre-wrap; overflow-wrap: anywhere; }
  .line { padding: 0 10px; color: var(--text-2); white-space: pre-wrap; overflow-wrap: anywhere; }
  .mark { user-select: none; }
  .line.add { color: var(--add); }
  .line.del { color: var(--del); }

  .qa-list { display: grid; gap: 8px; }
  .qa-row { display: grid; gap: 4px; padding: 8px 10px; border-radius: calc(8px * var(--round)); background: color-mix(in srgb, var(--text) 3%, transparent); }
  .qa-q { display: flex; flex-wrap: wrap; gap: 6px; font-size: 12.5px; color: var(--text-2); }
  .qa-head { color: var(--text); font-weight: 600; }
  .qa-answers { display: flex; flex-wrap: wrap; gap: 6px; }
  .qa-pill { padding: 2px 8px; border-radius: 999px; background: color-mix(in srgb, var(--primary) 16%, transparent); color: var(--primary); font-size: 12px; font-weight: 500; }
  .qa-empty { color: var(--muted); font-size: 12px; }

  .mini-todo { display: grid; gap: 3px; margin: 0; padding: 6px 10px; border-radius: calc(8px * var(--round)); background: color-mix(in srgb, var(--text) 3%, transparent); list-style: none; font-size: 12.5px; }
  .mini-todo-row { display: flex; align-items: baseline; gap: 7px; color: var(--text-2); }
  .mini-todo-row.is-active { color: var(--text); font-weight: 500; }
  .mini-todo-row.is-done { color: var(--muted); text-decoration: line-through; }
  .mini-mark { width: 12px; flex: none; color: var(--primary); font-size: 10px; }
  .mini-todo-row.is-done .mini-mark { color: var(--success); }

  .web-list { display: grid; gap: 6px; margin: 0; padding: 0; list-style: none; }
  .web-answer { margin: 0 0 8px; padding: 8px 10px; border-radius: calc(8px * var(--round)); background: color-mix(in srgb, var(--text) 3.5%, transparent); box-shadow: inset 2px 0 0 var(--primary); color: var(--text-2); font-size: 12.5px; line-height: 1.5; }
  .web-row { display: grid; gap: 2px; padding: 7px 10px; border-radius: calc(8px * var(--round)); background: color-mix(in srgb, var(--text) 3%, transparent); }
  .web-top { display: flex; flex-wrap: wrap; align-items: baseline; gap: 6px; }
  .web-link { color: var(--text); font-size: 12.5px; font-weight: 500; text-decoration: none; }
  .web-link:hover { text-decoration: underline; }
  .web-host { color: var(--muted); font-size: 11px; }
  .web-snippet { margin: 0; color: var(--text-2); font-size: 12px; line-height: 1.45; }

  .loc-list { display: grid; gap: 3px; margin: 0; padding: 6px 10px; border-radius: calc(8px * var(--round)); background: color-mix(in srgb, var(--text) 3%, transparent); list-style: none; }
  .sym-name { color: var(--text); font-weight: 500; }
  .sym-detail { margin-left: 6px; color: var(--muted); }
  .sym-pos { margin-left: 6px; color: var(--muted); font-size: 11px; }

  .glob-list { display: flex; flex-wrap: wrap; gap: 4px; padding: 6px 8px; border-radius: calc(8px * var(--round)); background: color-mix(in srgb, var(--text) 3%, transparent); }
  .glob-chip { padding: 2px 7px; border-radius: calc(5px * var(--round)); background: color-mix(in srgb, var(--text) 5%, transparent); color: var(--text-2); font-size: 11.5px; }
  .glob-chip:hover { background: color-mix(in srgb, var(--text) 10%, transparent); color: var(--text); }
  .glob-dir { padding: 2px 7px; color: var(--muted); font-size: 11.5px; }

  .done-box { display: grid; gap: 6px; padding: 8px 10px; border-radius: calc(8px * var(--round)); background: color-mix(in srgb, var(--text) 3%, transparent); font-size: 12.5px; }
  .done-summary { margin: 0; color: var(--text); line-height: 1.5; }
  .done-evidence { margin: 0; padding-left: 16px; color: var(--text-2); display: grid; gap: 2px; }

  .diag-list { display: grid; gap: 4px; padding: 6px 10px; border-radius: calc(8px * var(--round)); background: rgba(226, 162, 162, 0.06); box-shadow: 0 0 0 1px rgba(226, 162, 162, 0.14); font-size: 12px; }
  .diag-row { display: flex; flex-wrap: wrap; align-items: baseline; gap: 6px; color: var(--text-2); }
  .diag-sev { font-size: 11px; text-transform: uppercase; color: var(--error); }
  .diag-row.is-warn .diag-sev { color: var(--warning); }
  .diag-msg { color: var(--text-body); }
</style>
