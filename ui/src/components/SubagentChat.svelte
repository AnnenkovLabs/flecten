<script lang="ts">
  import type { AgentMessage } from "../../../shared/subagents";
  import { participantName as name } from "../lib/messenger.svelte";
  import { i18n, t } from "../lib/i18n.svelte";

  let { id, messages }: { id: string; messages: AgentMessage[] } = $props();
  const clock = $derived(new Intl.DateTimeFormat(i18n.locale, { hour: "2-digit", minute: "2-digit" }));
  const lookup = $derived(new Map(messages.map(message => [message.id, message])));
</script>

<section aria-label={t("Agent chat")}>
  <h3>{t("Agent chat")} <span>{messages.length}</span></h3>
  <div role="log" aria-label={t("Messages")}>
    {#each messages as message (message.id)}
      {@const reply = message.replyTo ? lookup.get(message.replyTo) : undefined}
      <article class:outgoing={message.from.id === id}>
        <header>
          <strong>{name(message.from)} → {name(message.to)}{#if message.alsoTo}, {name(message.alsoTo)}{/if}</strong>
          <time datetime={new Date(message.sentAt).toISOString()}>{clock.format(message.sentAt)}</time>
        </header>
        {#if reply}<blockquote>{reply.text}</blockquote>{/if}
        <p dir="auto">{message.text}</p>
      </article>
    {/each}
  </div>
</section>

<style>
  section { min-width: 0; }
  h3 { font-size: 14px; font-weight: 600; margin: 0 0 12px; }
  h3 span, time { font-variant-numeric: tabular-nums; font-size: 12px; color: var(--muted); font-weight: 400; }
  h3 span { margin-inline-start: 4px; }
  [role="log"] { display: flex; flex-direction: column; gap: 8px; }
  article { align-self: flex-start; max-width: min(85%, 58ch); padding: 10px 14px; background: var(--surface); border-radius: calc(12px * var(--round)) calc(12px * var(--round)) calc(12px * var(--round)) 4px; overflow-wrap: anywhere; }
  .outgoing { align-self: flex-end; background: color-mix(in srgb, var(--primary) 10%, var(--surface)); border-radius: calc(12px * var(--round)) calc(12px * var(--round)) 4px calc(12px * var(--round)); }
  header { display: flex; gap: 4px 16px; flex-wrap: wrap; justify-content: space-between; }
  strong { color: var(--text-2); font-size: 12px; font-weight: 600; }
  p { color: var(--text-body); margin: 4px 0 0; font-size: 14px; line-height: 1.5; white-space: pre-wrap; }
  blockquote { border-inline-start: 2px solid var(--primary); padding-inline-start: 8px; margin: 6px 0; color: var(--text-2); font-size: 13px; overflow: hidden; white-space: nowrap; text-overflow: ellipsis; }
</style>
