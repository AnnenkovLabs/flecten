<script lang="ts">
  import { McpResultDataSchema } from "../../../../shared/mcp";
  import { t } from "../../lib/i18n.svelte";
  import { readResult, structuredView, valueRows } from "../../lib/mcp/app-values";
  import type { RunAction } from "../../lib/types";
  import CopyButton from "../CopyButton.svelte";
  import Markdown from "../Markdown.svelte";
  import McpStructured from "./McpStructured.svelte";
  import McpValues from "./McpValues.svelte";

  // ponytail: a reply of megabytes would stall the Markdown renderer; the technical details keep all of it.
  const SHOWN = 20_000;

  let { action }: { action: RunAction } = $props();
  const rows = $derived(valueRows(action.detail?.input));
  const data = $derived(McpResultDataSchema.safeParse(action.detail?.resultData).data);
  const result = $derived(
    readResult(action.failed ? "" : (action.detail?.output ?? ""), data?.structuredContent),
  );
  const view = $derived(structuredView(result.data));
</script>

{#if rows.length > 0}
  <section>
    <span class="label">{t("Arguments")}</span>
    <div class="scroll"><McpValues {rows} /></div>
  </section>
{/if}
{#if result.text || view || result.data !== undefined}
  <section>
    <div class="head">
      <span class="label">{t("Result")}</span>
      {#if result.text}<CopyButton text={result.text} label={t("Copy output")} caption={t("Copy")} />{/if}
    </div>
    {#if result.text}<div class="scroll"><Markdown text={result.text.slice(0, SHOWN)} /></div>{/if}
    {#if view}
      <McpStructured {view} />
    {:else if !result.text}
      <p class="quiet">{t("The full result is in the technical details")}</p>
    {/if}
  </section>
{/if}

<style>
  section {
    display: grid;
    gap: 4px;
    min-width: 0;
  }

  .head {
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .label {
    flex: 1;
    color: var(--muted);
    font-size: 11.5px;
    font-weight: 500;
  }

  .scroll {
    max-height: 240px;
    overflow: auto;
    overscroll-behavior: contain;
  }

  .quiet {
    margin: 0;
    color: var(--muted);
    font-size: 12.5px;
  }
</style>
