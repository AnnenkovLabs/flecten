<script lang="ts">
  import { t } from "../lib/i18n.svelte";
  import { partialArgsPreview, toolIcon } from "../lib/agent";
  import type { PendingToolCall } from "../lib/types";
  import { toolName } from "../lib/tool-presentation";
  import { streamingField } from "../lib/partial-json";
  import Icon from "./Icon.svelte";

  let { calls }: { calls: PendingToolCall[] } = $props();
</script>

<div class="calls" aria-label={t("Preparing tool call")}>
  <span class="caption">{t("Preparing tool call")}</span>
  {#each calls as call, index (call.index)}
    <div class="call">
      <span class="call-icon" aria-hidden="true"><Icon name={toolIcon(call.name, { operation: streamingField(call.args, ["operation"]) })} size={14} /></span>
      <span class="name" data-tooltip={toolName(call.name, { agent: streamingField(call.args, ["agent"]), operation: streamingField(call.args, ["operation", "op"]) })}>{toolName(call.name, { agent: streamingField(call.args, ["agent"]), operation: streamingField(call.args, ["operation", "op"]) })}</span>
      {#if call.args}
        <span class="args" data-tooltip={partialArgsPreview(call.args)}>{partialArgsPreview(call.args)}</span>
      {/if}
      {#if index === calls.length - 1}
        <span class="caret" aria-hidden="true"></span>
      {/if}
    </div>
  {/each}
</div>

<style>
  .calls {
    display: grid;
    gap: 1px;
    margin: 2px 0 0 7px;
    padding: 2px 0 2px 10px;
    border-left: 1px solid var(--line);
  }

  .call {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
    min-height: 28px;
    padding: 2px 6px;
    color: var(--muted);
    font-size: 13px;
    line-height: 1.4;
    animation: call-in 380ms var(--ease-jelly) both;
  }

  .call-icon {
    display: grid;
    place-items: center;
    width: 16px;
    height: 16px;
    flex: none;
    color: var(--muted);
  }

  .name {
    flex: none;
    max-width: 52%;
    overflow: hidden;
    text-overflow: ellipsis;
    color: var(--text-2);
    font-weight: 450;
    white-space: nowrap;
  }

  .caption {
    padding: 2px 6px;
    color: var(--muted);
    font-size: 12px;
  }

  @media (prefers-reduced-motion: reduce) {
    .call, .caret { animation: none; }
  }

  .args {
    min-width: 0;
    overflow: hidden;
    color: var(--muted);
    font-family: var(--mono);
    font-size: 12px;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .caret {
    width: 2px;
    height: 13px;
    flex: none;
    border-radius: 2px;
    background: var(--primary);
    animation:
      caret 1s steps(2, start) infinite,
      caret-morph 2.4s var(--ease-jelly) infinite;
  }

  @keyframes call-in {
    0% {
      opacity: 0;
      transform: translateY(4px) scale(0.98);
    }
    64% {
      opacity: 1;
      transform: translateY(-1px) scale(1.005);
    }
    100% {
      opacity: 1;
      transform: none;
    }
  }

  @keyframes caret-morph {
    0%,
    100% {
      border-radius: 2px;
      transform: scaleY(1);
    }
    50% {
      border-radius: 999px;
      transform: scaleY(1.2);
    }
  }

  @keyframes caret {
    50% {
      opacity: 0;
    }
  }
</style>
