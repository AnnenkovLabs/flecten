<script lang="ts">
  import type { Snippet } from "svelte";
  import type { MoveFrom } from "../../lib/computers/api";
  import { moves } from "../../lib/computers/moves.svelte";
  import { moveErrorText, phaseText } from "../../lib/computers/texts";
  import { t } from "../../lib/i18n.svelte";
  import Icon from "../Icon.svelte";
  import MoveChat from "./MoveChat.svelte";

  let { taskId, at, children }: {
    taskId: string;
    at: MoveFrom;
    /** The composer, which is read-only while the chat is on its way or gone. */
    children: Snippet;
  } = $props();

  const line = $derived(moves.line(at, taskId, moves.mark(at, taskId)));
  const held = $derived(line !== null && line.kind !== "failed");
  const sending = $derived(
    line?.kind === "moving" && line.move?.phase === "sending" && line.move.total > 0 ? line.move : undefined,
  );
  const share = $derived(sending ? Math.min(100, Math.round((sending.bytes / sending.total) * 100)) : 0);
  let details = $state(false);
  let dialog = $state.raw<{ from: MoveFrom; choose: { location?: string | undefined } }>();

  const text = $derived.by(() => {
    if (!line) return "";
    const { name } = line;
    if (line.kind === "moving") return t("Moving to {0}", [name]);
    if (line.kind === "waiting") return t("{0} is offline. The move goes on when it is back.", [name]);
    if (line.kind === "unknown") return t("{0} went away before it said whether the chat arrived.", [name]);
    if (line.kind === "left") return t("This chat continues on {0}.", [name]);
    return moveErrorText(line.move.error ?? "failed", name);
  });
</script>

<div class="chat-move">
  {#if line}
    <div class="line">
      <p>
        <span role="status">{text}</span>
        {#if line.kind === "moving" && line.move}<span class="phase">{phaseText(line.move)}</span>{/if}
        {#if line.kind === "failed" && details}<span class="detail">{line.move.detail}</span>{/if}
      </p>
      <span class="actions">
        {#if line.kind === "left"}
          {@const peer = line.peer}
          <button class="st-btn st-btn--sm st-btn--primary" type="button" onclick={() => moves.open(taskId, at, peer)}>{t("Open there")}</button>
          <button class="st-btn st-btn--sm" type="button" onclick={() => (dialog = { from: peer, choose: at })}>{t("Bring it back")}</button>
        {:else if line.kind === "unknown"}
          {@const move = line.move}
          <button class="st-btn st-btn--sm" type="button" onclick={() => moves.cancel(move)}>{t("Take the chat back")}</button>
        {:else if line.kind === "failed"}
          {@const move = line.move}
          {#if move.detail}
            <button class="st-btn st-btn--quiet st-btn--sm" type="button" aria-expanded={details} onclick={() => (details = !details)}>{t("Details")}</button>
          {/if}
          <button class="st-btn st-btn--sm" type="button" onclick={() => (dialog = { from: at, choose: { location: move.to.location ?? undefined } })}>{t("Try again")}</button>
          <button class="st-icon-btn" type="button" aria-label={t("Dismiss")} onclick={() => moves.dismiss(move.id)}><Icon name="x" size={14} /></button>
        {:else if line.move && line.move.phase !== "finishing"}
          {@const move = line.move}
          <button class="st-btn st-btn--sm" type="button" onclick={() => moves.cancel(move)}>{t("Cancel")}</button>
        {/if}
      </span>
      {#if sending}
        <span class="progress" role="progressbar" aria-label={t("Sending")} aria-valuemin="0" aria-valuemax="100" aria-valuenow={share} style:width="{share}%"></span>
      {/if}
    </div>
  {/if}
</div>
<div class="hold" class:is-held={held} inert={held}>{@render children()}</div>

{#if dialog}
  <MoveChat sessionId={taskId} from={dialog.from} choose={dialog.choose} onClose={() => (dialog = undefined)} />
{/if}

<style>
  /* The same place and form as the line of an unreachable computer. */
  .chat-move { position: relative; z-index: 1; width: 100%; max-width: calc(var(--content-w) + 56px); margin-inline: auto; }
  .line {
    position: relative;
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 6px 8px;
    margin: 8px 28px 0;
    padding: 6px 8px 6px 11px;
    overflow: hidden;
    border-radius: calc(10px * var(--round));
    background: var(--surface);
    box-shadow: inset 0 1px 0 rgba(255, 255, 255, 0.045), 0 0 0 1px var(--line);
    color: var(--text-2);
    font-size: 12.5px;
    line-height: 1.45;
  }
  p { display: flex; flex: 1 1 220px; flex-wrap: wrap; column-gap: 8px; min-width: 0; margin: 0; text-wrap: pretty; overflow-wrap: anywhere; }
  .actions { display: flex; flex-wrap: wrap; align-items: center; gap: 6px 8px; margin-inline-start: auto; }
  .phase { color: var(--muted); font-variant-numeric: tabular-nums; }
  .detail { flex-basis: 100%; max-height: 8em; overflow: auto; color: var(--muted); font-family: var(--mono); font-size: 12px; white-space: pre-wrap; }
  .progress { position: absolute; inset-block-end: 0; inset-inline-start: 0; height: 2px; background: var(--primary); transition: width var(--t-touch) var(--ease); }
  @media (prefers-reduced-motion: reduce) { .progress { transition: none; } }
  .hold { display: contents; }
  .hold.is-held > :global(*) { opacity: 0.55; }
  @media (max-width: 600px) { .line { margin-inline: 12px; } }
</style>
