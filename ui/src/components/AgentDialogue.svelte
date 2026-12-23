<script lang="ts">
  import { tick } from "svelte";
  import type { AgentMessage, ChatPost } from "../../../shared/subagents";
  import { t } from "../lib/i18n.svelte";
  import { type Messenger, type Room, participantName } from "../lib/messenger.svelte";
  import Icon from "./Icon.svelte";
  import SubagentAvatar from "./SubagentAvatar.svelte";

  let { room, messenger, avatars, clock, onPost }: {
    room: Room;
    messenger: Messenger;
    avatars: Map<string, number>;
    clock: Intl.DateTimeFormat;
    onPost: (message: ChatPost) => Promise<void>;
  } = $props();
  const lookup = $derived(new Map(room.messages.map(message => [message.id, message])));
  const draft = $derived(messenger.drafts[room.key]);
  let log: HTMLDivElement;
  let input = $state<HTMLTextAreaElement>();
  let follow = true;
  $effect(() => {
    room.messages.length;
    if (follow) void tick().then(() => { if (log) log.scrollTop = log.scrollHeight; });
  });

  function reply(message: AgentMessage) {
    messenger.drafts[room.key] = { text: draft?.text ?? "", reply: message };
    input?.focus();
  }

  async function send() {
    if (!draft || draft.sending || !room.writable || !draft.text.trim()) return;
    const current = draft;
    const key = room.key;
    current.sending = true;
    current.failed = false;
    follow = true;
    try {
      await onPost({target: room.target, text: current.text, replyTo: current.reply?.id});
      delete messenger.drafts[key];
      if (input?.isConnected) input.focus();
    } catch {
      current.failed = true;
    } finally {
      current.sending = false;
    }
  }
</script>

<div class="history" bind:this={log} role="log" aria-label={t("Messages")}
  onscroll={() => follow = log.scrollHeight - log.scrollTop - log.clientHeight < 32}>
  <div class="stream">
    {#each room.messages as message (message.id)}
      {@const own = message.from.id === "user"}
      {@const quoted = message.replyTo ? lookup.get(message.replyTo) : undefined}
      <article class:own>
        {#if !own}
          {#if message.from.id === "parent"}<Icon name="mark" size={24} />
          {:else}<SubagentAvatar variant={avatars.get(message.from.id) ?? 0} size={34} />{/if}
        {/if}
        <div class="bubble">
          <div class="meta">
            <strong>{participantName(message.from)}</strong>
            <time datetime={new Date(message.sentAt).toISOString()}>{clock.format(message.sentAt)}</time>
          </div>
          {#if quoted}<blockquote>{participantName(quoted.from)} · {quoted.text}</blockquote>{/if}
          <p dir="auto">{message.text}</p>
        </div>
        {#if room.writable}
          <button class="reply" type="button" disabled={draft?.sending} aria-label={t("Reply")} data-tooltip={t("Reply")} onclick={() => reply(message)}>
            <Icon name="undo" size={17} />
          </button>
        {/if}
      </article>
    {:else}
      <div class="empty">
        <Icon name="chat" size={32} />
        <strong>{t("No messages yet")}</strong>
        {#if room.writable && room.target.kind === "team"}<span>{t("Everyone listed here will receive your message.")}</span>{/if}
      </div>
    {/each}
  </div>
</div>
{#if room.writable}
  <footer>
    {#if draft?.failed}<div role="alert">{t("Could not send the message. Try again.")}</div>{/if}
    <div class="compose">
      {#if draft?.reply}
        <div class="quote">
          <blockquote>{participantName(draft.reply.from)} · {draft.reply.text}</blockquote>
          <button type="button" disabled={draft.sending} aria-label={t("Cancel")} onclick={() => { if (draft) delete draft.reply; }}><Icon name="x" size={16}/></button>
        </div>
      {/if}
      <div class="row">
        <textarea bind:this={input} rows="1" maxlength="4000" aria-label={t("Write a message")} placeholder={t("Write a message")}
          value={draft?.text ?? ""} readonly={draft?.sending}
          oninput={(event) => messenger.drafts[room.key] = { ...draft, text: event.currentTarget.value, failed: false }}
          onkeydown={(event) => {
            if (event.key === "Enter" && !event.shiftKey && !event.isComposing) {
              event.preventDefault();
              void send();
            }
          }}></textarea>
        <button class="send" type="button" aria-label={t("Send")} disabled={!draft?.text.trim() || draft.sending} onclick={() => void send()}>
          <Icon name="arrow-up" size={19} stroke={2.2} />
        </button>
      </div>
    </div>
  </footer>
{/if}

<style>
  .history { overflow-y: auto; flex: 1; overscroll-behavior: contain; }
  .stream, footer { width: min(100%, 840px); margin-inline: auto; padding: 20px clamp(14px, 3cqw, 32px); }
  .stream { display: flex; min-height: 100%; flex-direction: column; justify-content: flex-end; gap: 14px; }
  .empty { margin: auto; display: grid; gap: 8px; justify-items: center; color: var(--muted); font-size: 13px; text-align: center; }
  .empty strong { color: var(--text); font-size: 16px; margin-top: 6px; }
  article { display: flex; gap: 8px; align-items: end; }
  .own { flex-direction: row-reverse; }
  .bubble { max-width: min(76%, 62ch); min-width: 0; background: var(--raised); border-radius: calc(16px * var(--round)) calc(16px * var(--round)) calc(16px * var(--round)) 4px; padding: 10px 15px 12px; }
  .own .bubble { border-radius: calc(16px * var(--round)) calc(16px * var(--round)) 4px calc(16px * var(--round)); background: color-mix(in srgb, var(--primary) 16%, var(--surface)); }
  .meta, .row, .quote { display: flex; align-items: center; justify-content: space-between; gap: 12px; }
  .meta { color: var(--text-2); font-size: 12px; }
  .own strong { color: var(--primary-hover); }
  time { font-variant-numeric: tabular-nums; color: var(--muted); font-size: 11px; }
  p { font-size: 14px; line-height: 1.55; overflow-wrap: anywhere; color: var(--text); margin: 4px 0 0; white-space: pre-wrap; }
  button { display: grid; place-items: center; width: 32px; height: 32px; flex: none; border-radius: 50%; color: var(--text-2); }
  button:hover { color: var(--text); background: var(--raised); }
  .reply { align-self: center; opacity: 0; }
  article:hover .reply, .reply:focus-visible { opacity: 1; }
  blockquote { margin: 6px 0; padding-inline-start: 10px; font-size: 13px; color: var(--text-2); border-inline-start: 2px solid var(--primary); white-space: nowrap; text-overflow: ellipsis; overflow: hidden; }
  footer { padding-top: 0; }
  .compose { padding: 8px 9px 8px 16px; border-radius: calc(20px * var(--round)); background: var(--raised); border: 1px solid var(--line-strong); }
  .compose:focus-within { border-color: color-mix(in srgb, var(--primary) 54%, transparent); }
  textarea { flex: 1; min-width: 0; min-height: 34px; max-height: 140px; field-sizing: content; padding: 6px 0; font: inherit; color: var(--text); font-size: 14px; line-height: 22px; resize: none; outline: none; background: transparent; border: none; }
  textarea::placeholder { color: var(--muted); }
  .send { align-self: flex-end; background: var(--primary); color: var(--on-primary); width: 34px; height: 34px; }
  .send:hover { color: var(--on-primary); background: var(--primary-hover); }
  .send:disabled { background: var(--raised-hover); color: var(--muted); }
  [role="alert"] { color: var(--error); margin-bottom: 8px; font-size: 13px; }
</style>
