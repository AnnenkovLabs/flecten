<script lang="ts">
  import { t } from "../lib/i18n.svelte";
  import { phone } from "../lib/phone.svelte";
  import { fileViewer } from "../lib/file-viewer.svelte";
  import { mcpCall } from "../lib/mcp/app-names";
  import McpDetail from "./mcp/McpDetail.svelte";
  import type { DiffHunk, RunAction } from "../lib/types";
  import { textArg, toolArgs } from "../lib/tool-presentation";
  import CopyButton from "./CopyButton.svelte";
  import Markdown from "./Markdown.svelte";
  import SubagentDetail from "./SubagentDetail.svelte";
  import ToolDetailBody from "./ToolDetailBody.svelte";

  let { action, openTechnical = false }: { action: RunAction; openTechnical?: boolean } = $props();
  let technicalOpen = $state(false);
  $effect(() => {
    if (openTechnical) technicalOpen = true;
  });

  const detail = $derived(action.detail);
  /** What the agent wrote to another chat, readable instead of JSON arguments. */
  const written = $derived.by(() => {
    if (action.tool !== "chats") return [];
    const args = toolArgs(detail?.input);
    return (["brief", "message"] as const)
      .map((key) => ({ label: key === "brief" ? ("Assigned task" as const) : ("Message" as const), text: textArg(args, key) }))
      .filter((part) => part.text);
  });
  const input = $derived(formatValue(detail?.input));
  const output = $derived(detail?.output ?? "");
  const error = $derived(detail?.error ?? "");
  const patch = $derived(formatHunks(detail?.hunks ?? []));
  const dataKind = $derived(
    detail?.resultData && typeof detail.resultData === "object"
      ? (detail.resultData as { kind?: unknown }).kind
      : undefined,
  );
  const mcp = $derived(mcpCall(action.tool ?? "", detail?.resultData) !== undefined);
  const hasStructuredView = $derived(
    mcp ||
    (detail?.patchFiles?.length ?? 0) > 0 ||
      dataKind === "question" ||
      dataKind === "todo" ||
      dataKind === "web_search" ||
      dataKind === "done" ||
      (dataKind === "lsp" &&
        ((detail?.resultData as { op?: unknown })?.op !== "hover")) ||
      (action.tool === "glob" && output.length > 0 && !output.startsWith("No files")),
  );
  const structured = $derived(formatValue((detail?.resultData as { structuredContent?: unknown } | undefined)?.structuredContent));
  const showRawOutput = $derived(
    Boolean(output) && action.tool !== "task" && !hasStructuredView && patch.length === 0,
  );
  const showFullSubject = $derived(
    Boolean(
      action.subject &&
        (action.subject.length > 64 || action.subject.includes("\n") || Boolean(action.explanation)),
    ),
  );
  // A command ran without a snapshot of the project.
  const unsaved = $derived(
    (detail?.resultData as { checkpoint?: { unavailable?: string } } | undefined)?.checkpoint?.unavailable,
  );
  const hasBody = $derived(
    input.length > 0 ||
      output.length > 0 ||
      error.length > 0 ||
      patch.length > 0 ||
      (detail?.patchFiles?.length ?? 0) > 0 ||
      detail?.fullOutputPath !== undefined ||
      detail?.file !== undefined ||
      detail?.exitCode !== undefined,
  );

  function formatValue(value: unknown): string {
    if (value === undefined) return "";
    if (typeof value === "string") return value;
    try {
      return JSON.stringify(value, null, 2);
    } catch {
      return String(value);
    }
  }

  function formatHunks(hunks: DiffHunk[]): string {
    return hunks
      .map((hunk) =>
        [
          hunk.header,
          ...hunk.lines.map(
            (line) =>
              `${line.kind === "add" ? "+" : line.kind === "del" ? "-" : " "}${line.text}`,
          ),
        ].join("\n"),
      )
      .join("\n");
  }

</script>

{#if hasBody}
  <div class="detail">
    {#if detail?.exitCode !== undefined ||
      detail?.fullOutputPath ||
      unsaved ||
      detail?.file}
      <div class="detail-meta">
        {#if detail?.exitCode !== undefined}
          <span class:is-failed={detail.exitCode !== 0}>{t("Exit code {0}", [detail.exitCode])}</span>
        {/if}
        {#if unsaved}<span>{t("Cannot be undone: {0}", [unsaved])}</span>{/if}
        {#if detail?.file && !action.failed}
          {@const file = detail.file}
          <button
            class="detail-link"
            type="button"
            data-tooltip={t("Open {0} in the built-in viewer", [file])}
            onclick={() => void fileViewer.open(file, detail.line)}
          > {t("Open file")} </button>
        {/if}
        {#if detail?.fullOutputPath}
          {@const log = detail.fullOutputPath}
          <button
            class="detail-link"
            type="button"
            data-tooltip={log}
            onclick={() => void fileViewer.open(log)}
          > {t("Full log")} </button>
        {/if}
      </div>
    {/if}

    {#if error}
      <section class="detail-section">
        <span class="detail-label">{t("Error")}</span>
        <pre class="code scroll error-text">{error}</pre>
      </section>
    {/if}

    {#if action.tool === "task"}
      <SubagentDetail {action} />
    {:else if showFullSubject && action.subject && !mcp}
      <p class="detail-subject">{action.subject}</p>
    {/if}

    {#if mcp}
      <McpDetail {action} />
    {:else if action.tool !== "task"}
      <ToolDetailBody {action} />
    {/if}

    {#each written as part (part.label)}
      <section class="detail-section">
        <span class="detail-label">{t(part.label)}</span>
        <div class="scroll"><Markdown text={part.text} /></div>
      </section>
    {/each}

    {#if showRawOutput}
      <section class="detail-section">
        <div class="detail-head">
          <span class="detail-label">{t("Output")}</span>
          <CopyButton text={output} label={t("Copy output")} caption={t("Copy")} />
        </div>
        <pre class="code scroll">{output}</pre>
      </section>
    {/if}

    {#if (input || action.tool) && (!phone.current || technicalOpen)}
      <details class="technical" bind:open={technicalOpen}>
        <summary>{t("Technical details")}</summary>
        {#if action.tool}<p class="tool-name">{t("Tool: {0}", [action.tool])}</p>{/if}
        {#if input}
          <section class="detail-section"><span class="detail-label">{t("Arguments")}</span><pre class="code scroll">{input}</pre></section>
        {/if}
        {#if output && (action.tool === "task" || mcp)}
          <section class="detail-section"><span class="detail-label">{t("Full response")}</span><pre class="code scroll">{output}</pre></section>
        {/if}
        {#if mcp && structured}
          <section class="detail-section"><span class="detail-label">{t("Structured data")}</span><pre class="code scroll">{structured}</pre></section>
        {/if}
      </details>
    {/if}

    {#if patch}
      <section class="detail-section">
        <div class="detail-head">
          <span class="detail-label">{t("Patch")}</span>
          <CopyButton text={patch} label={t("Copy patch")} caption={t("Copy")} />
        </div>
        <div class="patch scroll">
          {#each detail?.hunks ?? [] as hunk, hunkIndex (hunkIndex)}
            <div class="hunk">{hunk.header}</div>
            {#each hunk.lines as line, lineIndex (lineIndex)}
              <div class="line" class:add={line.kind === "add"} class:del={line.kind === "del"}><span
                  class="mark">{line.kind === "add" ? "+" : line.kind === "del" ? "−" : " "}</span>{line.text}</div>
            {/each}
          {/each}
        </div>
      </section>
    {/if}
  </div>
{/if}

<style>
  .detail {
    display: grid;
    gap: 8px;
    padding: 6px 6px 10px 30px;
  }

  .detail-subject {
    margin: 0;
    color: var(--text-2);
    font-size: 12.5px;
    line-height: 1.5;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }

  .technical summary {
    display: flex;
    align-items: center;
    min-height: 28px;
    color: var(--muted);
    font-size: 12px;
    cursor: pointer;
    user-select: none;
  }

  .technical summary:hover {
    color: var(--text-2);
  }

  .technical summary:focus-visible {
    outline: 2px solid var(--primary);
    outline-offset: 2px;
    border-radius: 4px;
  }

  .technical section + section {
    margin-top: 10px;
  }

  .tool-name {
    margin: 2px 0 6px;
    color: var(--muted);
    font-size: 11.5px;
    overflow-wrap: anywhere;
  }

  .detail-meta {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 4px 12px;
    color: var(--muted);
    font-size: 12px;
    line-height: 1.4;
  }

  .detail-meta .is-failed {
    color: var(--warning);
  }

  .detail-link {
    display: inline-flex;
    align-items: center;
    min-height: 24px;
    color: var(--text-2);
    font-size: 12px;
    text-decoration: underline;
    text-decoration-color: color-mix(in srgb, var(--text) 24%, transparent);
    text-decoration-skip-ink: auto;
    text-underline-offset: 3px;
    transition:
      color 200ms var(--ease),
      text-decoration-color 200ms var(--ease);
  }

  .detail-link:hover {
    color: var(--text);
    text-decoration-color: currentColor;
  }

  .detail-link:focus-visible {
    border-radius: 4px;
    outline: 2px solid var(--primary);
    outline-offset: 2px;
  }

  .detail-section {
    display: grid;
    gap: 4px;
    min-width: 0;
  }

  .detail-head {
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .detail-label {
    flex: 1;
    color: var(--muted);
    font-size: 11.5px;
    font-weight: 500;
  }

  .code {
    margin: 0;
    padding: 8px 10px;
    border-radius: calc(8px * var(--round));
    background: color-mix(in srgb, var(--text) 3.5%, transparent);
    box-shadow: inset 0 1px 0 rgba(240, 239, 237, 0.04);
    color: var(--text-2);
    font-family: var(--mono);
    font-size: 12px;
    line-height: 1.5;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }

  .scroll {
    max-height: 240px;
    overflow: auto;
    overscroll-behavior: contain;
  }

  .error-text {
    background: rgba(226, 162, 162, 0.07);
    box-shadow:
      inset 0 1px 0 rgba(240, 239, 237, 0.04),
      0 0 0 1px rgba(226, 162, 162, 0.16);
    color: var(--error);
  }

  .patch {
    padding: 6px 0;
    border-radius: calc(8px * var(--round));
    background: color-mix(in srgb, var(--text) 3.5%, transparent);
    box-shadow: inset 0 1px 0 rgba(240, 239, 237, 0.04);
    font-family: var(--mono);
    font-size: 12px;
    line-height: 1.5;
  }

  .hunk {
    padding: 2px 10px;
    color: var(--muted);
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }

  .line {
    padding: 0 10px;
    color: var(--text-2);
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }

  .mark {
    user-select: none;
  }

  .line.add {
    color: var(--add);
  }

  .line.del {
    color: var(--del);
  }

</style>
