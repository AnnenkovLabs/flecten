<script lang="ts">
  import { onMount } from "svelte";
  import type { ScheduleView } from "../../../../shared/schedule";
  import { t } from "../../lib/i18n.svelte";
  import { dateTimeText, whenText } from "../../lib/schedule-when";
  import { schedules } from "../../lib/schedules.svelte";
  import FloatingMenu from "../FloatingMenu.svelte";
  import Icon from "../Icon.svelte";
  import "../sidebar-menu.css";

  let { onOpenChat }: { onOpenChat: (chat: string) => void } = $props();

  let menu = $state<{ id: string; anchor: HTMLElement }>();
  /** The row that asks before it deletes. */
  let deleting = $state<string>();

  const outcomes = $derived({
    running: t("Running"),
    done: t("Done"),
    failed: t("Failed"),
    stopped: t("Stopped"),
    interrupted: t("Interrupted"),
  });

  function status(entry: ScheduleView): string {
    if (entry.paused?.reason === "missed") return t("Missed by more than seven days");
    if (entry.paused) return t("Paused after three failures");
    if (!entry.enabled) return t("Off");
    // A single moment already says when it runs.
    return entry.nextRun && entry.when.kind !== "once" ? t("Next {0}", [dateTimeText(entry.nextRun)]) : "";
  }

  function pick(action: (id: string) => void): void {
    const id = menu?.id;
    menu = undefined;
    if (id) action(id);
  }

  onMount(() => schedules.follow());
</script>

<section class="settings-section" aria-labelledby="settings-schedule">
  <h2 id="settings-schedule">{t("Schedule")}</h2>
  {#if schedules.error}
    <div class="st-empty" role="alert">
      <span>{schedules.error}</span>
      <button class="st-btn st-btn--quiet st-btn--sm" type="button" onclick={() => schedules.load()}>{t("Retry")}</button>
    </div>
  {:else if schedules.list.length === 0}
    <div class="st-card">
      <div class="st-empty">{t("Nothing is scheduled. Ask the agent to do something later or regularly, such as every weekday at nine.")}</div>
    </div>
  {:else}
    <div class="st-card">
      {#each schedules.list as entry (entry.id)}
        <div class="st-row">
          <div class="st-row-copy">
            <span class="st-row-title">{entry.title}</span>
            <span class="st-row-desc">{[whenText(entry.when), status(entry)].filter(Boolean).join(" · ")}</span>
            {#if entry.paused?.detail}
              <span class="st-row-desc is-warning">{entry.paused.detail}</span>
            {/if}
            {#if entry.lastRun}
              {@const last = entry.lastRun}
              <span class="st-row-desc">
                {t("Last run {0}: {1}", [dateTimeText(last.at), outcomes[last.outcome]])}
                <button class="open-chat" type="button" onclick={() => onOpenChat(last.chat)}>{t("Open chat")}</button>
              </span>
            {/if}
          </div>
          <div class="st-row-control">
            {#if deleting === entry.id}
              <button class="st-btn st-btn--quiet st-btn--sm" type="button" onclick={() => (deleting = undefined)}>{t("Cancel")}</button>
              <button class="st-btn st-btn--danger st-btn--sm" type="button" onclick={() => void schedules.remove(entry.id)}>{t("Delete")}</button>
            {:else}
              <label class="st-switch">
                <input type="checkbox" checked={entry.enabled} aria-label={t("Turn on {0}", [entry.title])}
                  onchange={(event) => void schedules.setEnabled(entry.id, event.currentTarget.checked)} />
                <span class="st-switch-track" aria-hidden="true"></span>
              </label>
              <button class="st-icon-btn" type="button" aria-label={t("Actions for {0}", [entry.title])} aria-haspopup="menu" aria-expanded={menu?.id === entry.id}
                onclick={(event) => (menu = { id: entry.id, anchor: event.currentTarget })}>
                <Icon name="more" size={16} />
              </button>
            {/if}
          </div>
        </div>
      {/each}
    </div>
    <p class="st-group-note">{t("Schedules run while Flecten is open.")}</p>
  {/if}
</section>

{#if menu}
  <FloatingMenu role="menu" anchor={menu.anchor} label={t("Actions")} width={200} preferred="below" align="end" onClose={() => (menu = undefined)}>
    <div class="sidebar-action-list">
      <button type="button" role="menuitem" tabindex="-1" onclick={() => pick((id) => void schedules.run(id))}><Icon name="refresh" />{t("Run now")}</button>
      <button type="button" role="menuitem" tabindex="-1" onclick={() => pick((id) => (deleting = id))}><Icon name="trash" />{t("Delete")}</button>
    </div>
  </FloatingMenu>
{/if}

<style>
  .st-row-desc {
    font-variant-numeric: tabular-nums;
  }

  .is-warning {
    color: var(--warning);
  }

  .open-chat {
    min-height: 24px;
    margin-left: 6px;
    color: var(--text-2);
    text-decoration: underline;
    text-underline-offset: 2px;
  }

  .open-chat:hover {
    color: var(--text);
  }
</style>
