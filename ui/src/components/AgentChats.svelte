<script lang="ts">
  import type { ChatPost } from "../../../shared/subagents";
  import { i18n, t } from "../lib/i18n.svelte";
  import { chatDirectory, type Messenger, participantName, type Room } from "../lib/messenger.svelte";
  import type { SubagentView } from "../lib/run/subagents.svelte";
  import AgentDialogue from "./AgentDialogue.svelte";
  import Icon from "./Icon.svelte";
  import SubagentAvatar from "./SubagentAvatar.svelte";

  let { agents, messenger, onPost, docked }: {
    agents: readonly SubagentView[];
    messenger: Messenger;
    onPost: (message: ChatPost) => Promise<void>;
    docked: boolean;
  } = $props();
  let search = $state("");
  let showList = $state(true);
  const rooms = $derived(chatDirectory(agents));
  const current = $derived(rooms.find(room => room.key === messenger.selected) ?? rooms[0]);
  const avatars = $derived(new Map(agents.map(agent => [agent.id, agent.avatar])));
  const clock = $derived(new Intl.DateTimeFormat(i18n.locale, {hour: "2-digit", minute: "2-digit"}));
  const filtered = $derived(rooms.filter(room => room.title.toLocaleLowerCase(i18n.locale)
    .includes(search.trim().toLocaleLowerCase(i18n.locale))));
</script>

{#snippet avatar(room: Room)}
  <span class="faces" aria-hidden="true">
    {#if room.target.kind === "team"}
      <span class="team"><Icon name="chat" size={21} /></span>
    {:else}
      {#each room.people as person, index}
        <span class:second={index === 1}>
          {#if person.id === "parent"}<Icon name="mark" size={22} />
          {:else}<SubagentAvatar variant={avatars.get(person.id) ?? 0} size={31} />{/if}
        </span>
      {/each}
    {/if}
  </span>
{/snippet}

<div class="chats" role="tabpanel" id="pane-chats" aria-labelledby={docked ? "dock-tab-chats" : "tab-chats"} class:list={showList}>
  <nav aria-label={t("Chats")}>
    <div class="finder">
      <label>
        <Icon name="search" size={16} />
        <input type="search" aria-label={t("Search chats")} placeholder={t("Search chats")} bind:value={search} />
      </label>
    </div>
    <div class="rooms">
      {#each filtered as room (room.key)}
        {@const last = room.messages.at(-1)}
        <button type="button" aria-current={room.key === current?.key ? "true" : undefined}
          onclick={() => { messenger.selected = room.key; showList = false; }}>
          {@render avatar(room)}
          <span class="content">
            <span class="meta">
              <strong>{room.title}</strong>
              {#if last}<time datetime={new Date(last.sentAt).toISOString()}>{clock.format(last.sentAt)}</time>{/if}
            </span>
            <span class="preview">
              {#if last}{participantName(last.from)} · {last.text}
              {:else if !room.writable}{t("Read-only")}
              {:else if room.target.kind === "team"}{room.people.map(participantName).join(", ")}
              {:else}{t("No messages yet")}{/if}
            </span>
          </span>
        </button>
      {:else}
        <p>{t("No chats found")}</p>
      {/each}
    </div>
  </nav>
  {#if current}
    <div class="thread">
      <header>
        <button type="button" aria-label={t("Back")} onclick={() => showList = true}><Icon name="chevron-right" /></button>
        {@render avatar(current)}
        <span class="content">
          <strong>{current.title}</strong>
          <span class="preview" title={current.people.map(participantName).join(", ")}>
            {#if !current.writable}{t("Read-only")}
            {:else if current.target.kind === "team"}{current.people.map(participantName).join(", ")}
            {:else}{t("Both agents will receive your message.")}{/if}
          </span>
        </span>
      </header>
      {#key current.key}
        <AgentDialogue room={current} {avatars} {clock} {onPost} {messenger} />
      {/key}
    </div>
  {/if}
</div>

<style>
  .chats { container-type: inline-size; display: flex; flex: 1; min-width: 0; min-height: 0; background: var(--bg); }
  nav, .thread { display: flex; min-width: 0; flex-direction: column; }
  nav { width: clamp(250px, 28%, 338px); border-inline-end: 1px solid var(--line); background: var(--panel); }
  .thread { flex: 1; }
  .finder, header { display: flex; align-items: center; min-height: 70px; padding: 12px 16px; border-bottom: 1px solid var(--line); }
  header { gap: 12px; padding-inline: 24px; }
  header button { display: none; transform: rotate(180deg); padding: 8px; }
  label { display: flex; gap: 9px; align-items: center; flex: 1; min-width: 0; padding: 0 12px; color: var(--muted); border-radius: calc(10px * var(--round)); background: var(--raised); }
  label:focus-within { outline: 1px solid var(--primary); }
  input { min-width: 0; flex: 1; height: 36px; color: var(--text); font: inherit; font-size: 13px; border: 0; outline: none; background: transparent; }
  input::placeholder { color: var(--muted); }
  .rooms { padding: 8px; overflow-y: auto; overscroll-behavior: contain; }
  .rooms button { display: flex; align-items: center; gap: 12px; width: 100%; padding: 12px; text-align: start; border-radius: calc(12px * var(--round)); }
  .rooms button:hover { background: var(--surface); }
  .rooms button[aria-current] { background: color-mix(in srgb, var(--primary) 13%, var(--surface)); }
  [aria-current] strong { color: var(--primary-hover); }
  .content { min-width: 0; flex: 1; display: flex; gap: 4px; flex-direction: column; }
  .meta { display: flex; align-items: baseline; gap: 8px; justify-content: space-between; }
  strong, .preview { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  strong { font-size: 14px; color: var(--text); font-weight: 650; }
  header strong { font-size: 16px; }
  .preview, p { color: var(--muted); font-size: 13px; line-height: 18px; }
  p { text-align: center; }
  time { color: var(--muted); font-variant-numeric: tabular-nums; font-size: 11px; }
  .faces { display: block; flex: none; width: 42px; height: 42px; position: relative; color: var(--text-2); }
  .faces > span { position: absolute; display: grid; place-items: center; width: 30px; height: 30px; }
  .faces .second { bottom: 0; right: 0; }
  .faces .team { inset: 2px; width: auto; height: auto; background: var(--raised); color: var(--primary); border-radius: 50%; }
  @container (max-width: 690px) {
    .chats.list .thread, .chats:not(.list) nav { display: none; }
    nav { width: 100%; border: 0; }
    header { padding-inline: 8px 16px; gap: 8px; }
    header button { display: grid; }
  }
</style>
