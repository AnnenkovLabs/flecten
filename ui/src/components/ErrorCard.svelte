<script lang="ts">
  import { t } from "../lib/i18n.svelte";
  import { useChat } from "../lib/run/chat-scope";
  import { compactContext, continueTask } from "../lib/run/intents";
  import { classifyErrorCard } from "../lib/run-errors";
  import type { ErrorItem } from "../lib/run-errors";
  import { settings } from "../lib/settings.svelte";
  import ErrorMascot from "./ErrorMascot.svelte";
  import Icon from "./Icon.svelte";

  let { item, onRepeat }: { item: ErrorItem; onRepeat?: ((prompt?: string) => void) | undefined } = $props();

  const card = $derived(classifyErrorCard(item));
  const side = useChat();
  const retry = $derived(item.returned ? undefined : onRepeat);

  function openProviders(): void {
    void settings.openPanel("providers");
  }

  function compactHistory(): void {
    compactContext(side?.id);
  }
</script>

<div class="error-card feedback-surface" data-feedback={card.tone === "warn" ? "warn" : "error"} data-error-kind={card.kind} role="alert">
  <div class="error-layout">
    <ErrorMascot kind={card.kind} />
    <div class="error-body">
      <div class="error-title-row">
        <p class="error-title">{card.title}</p>
        {#if card.badge}
          <span class="error-badge">{card.badge}</span>
        {/if}
      </div>
      <p class="error-desc">{card.description}</p>
      <div class="error-actions">
        {#if card.action === "providers"}
          <button class="error-action is-primary" type="button" onclick={openProviders}>
            <Icon name="settings" size={14} /> {t("Open Providers")}
          </button>
          {#if retry}
            <button class="error-action" type="button" onclick={() => retry()}>
              <Icon name="refresh" size={14} /> {t("Retry")}
            </button>
          {/if}
        {:else if card.action === "compact"}
          <button class="error-action is-primary" type="button" onclick={compactHistory}>
            <Icon name="layers" size={14} /> {t("Compact context")}
          </button>
          {#if onRepeat}
            <button class="error-action" type="button" onclick={() => continueTask(side?.id)}>
              <Icon name="chevron-right" size={14} /> {t("Continue")}
            </button>
          {/if}
        {:else if onRepeat && card.action === "continue"}
          <button class="error-action" type="button" onclick={() => continueTask(side?.id)}>
            <Icon name="chevron-right" size={14} /> {t("Continue")}
          </button>
        {:else if retry}
          <button class="error-action" type="button" onclick={() => retry()}>
            <Icon name="refresh" size={14} /> {t("Retry")}
          </button>
        {/if}
      </div>
      <details class="feedback-details">
        <summary><Icon name="chevron-right" size={13} />{t("Details")}</summary>
        <pre>{item.text || t("No details")}</pre>
      </details>
    </div>
  </div>
</div>

<style>
  .error-card {
    max-width: none;
    margin-top: 16px;
    padding: 12px 14px;
    container-type: inline-size;
  }

  @container (width < 290px) {
    .error-layout > :global(.error-mascot) { display: none; }
  }

  .error-layout {
    display: flex;
    align-items: flex-start;
    gap: 14px;
  }

  .error-body {
    flex: 1;
    min-width: 0;
  }

  .error-title-row {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px;
  }

  .error-title {
    margin: 0;
    color: var(--text);
    font-size: 14.5px;
    font-weight: 600;
    line-height: 1.35;
    overflow-wrap: anywhere;
  }

  .error-badge {
    display: inline-flex;
    align-items: center;
    padding: 2px 7px;
    border-radius: 999px;
    background: color-mix(in srgb, var(--text) 6%, transparent);
    color: var(--muted);
    font-size: 11px;
    line-height: 1.3;
  }

  .error-desc {
    margin: 4px 0 0;
    color: var(--text-2);
    font-size: 13px;
    line-height: 1.5;
    text-wrap: pretty;
    overflow-wrap: anywhere;
  }

  .error-actions {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px;
    margin-top: 10px;
  }

  .error-actions:empty { display: none; }

  .error-action {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    min-height: 30px;
    padding: 0 11px;
    border-radius: calc(7px * var(--round));
    background: var(--raised);
    color: var(--text-2);
    font-size: 12.5px;
    font-weight: 500;
    transition:
      background-color var(--t-touch) var(--ease),
      color var(--t-touch) var(--ease);
  }

  .error-action:hover {
    background: var(--raised-hover);
    color: var(--text);
  }

  .error-action.is-primary {
    background: color-mix(in srgb, var(--primary) 14%, transparent);
    color: var(--text);
    box-shadow: inset 0 0 0 1px color-mix(in srgb, var(--primary) 24%, transparent);
  }

  .error-action.is-primary:hover {
    background: color-mix(in srgb, var(--primary) 22%, transparent);
  }

  .error-card details {
    margin-top: 8px;
    color: var(--muted);
    font-size: 12px;
  }

  .error-card summary {
    padding: 4px 3px;
    color: var(--muted);
  }

  .error-card summary:hover {
    color: var(--text-2);
  }

  .error-card pre {
    max-height: 200px;
    margin: 4px 0 0;
    padding: 8px 10px;
    border-radius: calc(8px * var(--round));
    background: rgba(0, 0, 0, 0.22);
    box-shadow: inset 0 1px 2px rgba(0, 0, 0, 0.2);
    overflow: auto;
    color: var(--muted);
    font-size: 12px;
    line-height: 1.5;
    overflow-wrap: anywhere;
    white-space: pre-wrap;
  }
</style>
