<script lang="ts">
  import { composerDrafts, composerTaskKey } from "../../lib/composer/drafts.svelte";
  import { requestAgent } from "../../lib/desktop";
  import { t } from "../../lib/i18n.svelte";
  import { setContextNote, widgetNotes, type ContextNote } from "../../lib/mcp/app-store.svelte";
  import type { ThreadItem } from "../../lib/types";
  import Icon from "../Icon.svelte";

  /** What widgets put into the next message: said above the composer, so nothing goes out unseen. */
  let { sessionId, items }: { sessionId: string; items: ThreadItem[] } = $props();

  const sentAt = $derived.by(() => {
    const last = items.findLast((item) => item.kind === "message" && !item.actor);
    return last?.kind === "message" && last.at ? Date.parse(last.at) : 0;
  });
  const notes = $derived((widgetNotes.context[sessionId] ?? []).filter((note) => note.at > sentAt));
  const draft = $derived(composerDrafts.values[composerTaskKey(sessionId)] ?? "");
  const added = $derived(widgetNotes.added[sessionId]);

  $effect(() => {
    if (!draft) delete widgetNotes.added[sessionId];
  });

  async function remove(note: ContextNote): Promise<void> {
    await requestAgent({ type: "mcp.app.context", sessionId, callId: note.callId, server: note.server, text: "" });
    setContextNote(sessionId, { callId: note.callId });
  }
</script>

{#if notes.length > 0 || (added && draft)}
  <div class="notes">
    {#if added && draft}<span class="added">{t("Added by {0}", [added])}</span>{/if}
    {#each notes as note (note.callId)}
      <span class="st-chip note">
        <Icon name="attachment" size={12} />
        <span class="text">{t("{0}: context from the widget", [note.serverName])}</span>
        <button type="button" aria-label={t("Remove context from {0}", [note.serverName])} onclick={() => void remove(note)}>
          <Icon name="x" size={12} />
        </button>
      </span>
    {/each}
  </div>
{/if}

<style>
  .notes {
    position: relative;
    z-index: 2;
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px;
    width: 100%;
    max-width: calc(var(--content-w) + 56px);
    margin-inline: auto;
    padding: 6px clamp(12px, 3vi, 28px) 0;
  }

  .added {
    color: var(--muted);
    font-size: 12px;
  }

  .note {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
    max-width: 100%;
  }

  .text {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  button {
    display: grid;
    flex: none;
    place-items: center;
    width: 24px;
    height: 24px;
    margin: -4px -6px -4px 0;
    border-radius: calc(6px * var(--round));
    color: var(--muted);
  }

  button:hover {
    background: color-mix(in srgb, var(--text) 7%, transparent);
    color: var(--text);
  }
</style>
