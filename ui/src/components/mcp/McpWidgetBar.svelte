<script lang="ts">
  import { t } from "../../lib/i18n.svelte";
  import type { Answer, Ask } from "../../lib/mcp/app-host";
  import { valueRows } from "../../lib/mcp/app-values";
  import McpValues from "./McpValues.svelte";

  interface Props {
    ask: Ask;
    serverName: string;
    onAnswer: (answer: Answer) => void;
  }
  let { ask, serverName, onAnswer }: Props = $props();
  const title = $derived(
    ask.kind === "call"
      ? t("{0} wants to run: {1}", [serverName, ask.title])
      : t("Open {0}?", [ask.host]),
  );
  const rows = $derived(ask.kind === "call" ? valueRows(ask.args) : []);
</script>

<div class="bar feedback-surface" data-feedback="warn" role="group" aria-label={title}>
  <p class="title" role="status">{title}</p>
  {#if ask.kind === "link"}
    <p class="address">{ask.url}</p>
  {:else if rows.length > 0}
    <div class="args"><McpValues {rows} clamp /></div>
  {/if}
  <div class="actions">
    <button class="st-btn st-btn--primary" type="button" onclick={() => onAnswer("once")}>
      {ask.kind === "call" ? t("Allow") : t("Open")}
    </button>
    <button class="st-btn" type="button" onclick={() => onAnswer("always")}>
      {ask.kind === "call" ? t("Allow for this chat") : t("Always open {0}", [ask.host])}
    </button>
    {#if ask.kind === "call"}
      <button class="st-btn st-btn--danger" type="button" onclick={() => onAnswer("refuse")}>{t("Refuse")}</button>
    {:else}
      <button class="st-btn st-btn--quiet" type="button" onclick={() => onAnswer("refuse")}>{t("Cancel")}</button>
    {/if}
  </div>
</div>

<style>
  .bar {
    display: grid;
    gap: 8px;
    margin-top: 6px;
    padding: 10px 12px;
    max-height: 45dvh;
    overflow-y: auto;
  }

  .title {
    margin: 0;
    color: var(--text);
    font-size: 13px;
    font-weight: 600;
    overflow-wrap: anywhere;
  }

  .args {
    display: grid;
  }

  .address {
    margin: 0;
    color: var(--text-2);
    font-size: 12.5px;
    overflow-wrap: anywhere;
  }

  .actions {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }

  .actions .st-btn {
    max-width: 100%;
    overflow: hidden;
    text-overflow: ellipsis;
  }
</style>
