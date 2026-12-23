<script lang="ts">
  import type { Computer } from "../../../../shared/computers";
  import { computers } from "../../lib/computers/store.svelte";
  import { t } from "../../lib/i18n.svelte";
  import { settings } from "../../lib/settings.svelte";
  import Spinner from "../git/Spinner.svelte";

  let { computer, live = false, centred = false }: {
    /** The computer of the folder in front, while it cannot be reached. */
    computer: Computer | undefined;
    /** The agent was at work when the computer went out of reach. */
    live?: boolean;
    /** In place of a thread that has nothing to show yet. */
    centred?: boolean;
  } = $props();

  // A short drop shows nothing.
  const away = $derived(Boolean(computer));
  let late = $state(false);
  $effect(() => {
    if (!away) return;
    const timer = setTimeout(() => (late = true), 2000);
    return () => {
      clearTimeout(timer);
      late = false;
    };
  });

  const busy = $derived(computer?.status === "connecting");
  const text = $derived.by(() => {
    if (!computer) return "";
    const { name, status } = computer;
    if (status === "refused") return t("{0} removed this computer. Pair it again in settings.", [name]);
    if (status === "outdated") return t("Flecten on {0} is too old for this. Update it there.", [name]);
    return centred
      ? t("{0} is offline. This chat opens as soon as it is back.", [name])
      : t(live ? "{0} is out of reach. If it is still on, the agent keeps working there, and this chat catches up by itself." : "{0} is out of reach. This chat catches up by itself as soon as it is back.", [name]);
  });
</script>

<div class="away" class:centred role="status">
  {#if late && computer}
    <div class="line">
      <p>{text}</p>
      {#if computer.status === "refused"}
        <button class="st-btn st-btn--sm" type="button" onclick={() => void settings.openPanel("computers")}>
          {t("Open settings")}
        </button>
      {:else if !centred && computer.status !== "outdated"}
        <button class="st-btn st-btn--sm" type="button" aria-busy={busy} aria-disabled={busy}
          onclick={() => { if (!busy) void computers.retry(computer.id); }}>
          {#if busy}<Spinner />{/if}{t("Try now")}
        </button>
      {/if}
    </div>
  {/if}
</div>

<style>
  .away {
    position: relative;
    z-index: 1;
    width: 100%;
    max-width: calc(var(--content-w) + 56px);
    margin-inline: auto;
  }
  .line {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 6px 12px;
    margin: 8px 28px 0;
    padding: 6px 8px 6px 11px;
    border-radius: calc(10px * var(--round));
    background: var(--surface);
    box-shadow:
      inset 0 1px 0 rgba(255, 255, 255, 0.045),
      0 0 0 1px var(--line);
    color: var(--text-2);
    font-size: 12.5px;
    line-height: 1.45;
  }
  p { flex: 1 1 220px; min-width: 0; text-wrap: pretty; }
  /* The start screen's composer has no side padding of its own. */
  :global(.ns) .line { margin: 0 0 8px; }
  .away.centred {
    display: flex;
    flex: 1;
    min-height: 0;
    align-items: center;
    justify-content: center;
  }
  .centred .line {
    flex-direction: column;
    margin: 0 28px;
    padding: 0;
    background: none;
    box-shadow: none;
    color: var(--muted);
    font-size: 13.5px;
    text-align: center;
  }
  .centred p { flex: none; }
</style>
