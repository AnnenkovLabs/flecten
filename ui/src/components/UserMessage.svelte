<script lang="ts">
  import { t } from "../lib/i18n.svelte";
  import type { MessageVersions } from "../lib/message-types";
  import { relativeTime, timeTitle } from "../lib/ui-polish";
  import Icon from "./Icon.svelte";
  import TwinBlob from "./twin/TwinBlob.svelte";
  import TwinCharacter from "./twin/TwinCharacter.svelte";

  interface Props {
    text: string;
    actor?: "user" | "twin" | undefined;
    at?: string | undefined;
    now?: number;
    versions?: MessageVersions | undefined;
    disabled?: boolean;
    onEdit?: ((text: string) => void) | undefined;
    onSelectVersion?: ((variantId: string) => Promise<boolean>) | undefined;
  }

  let { text, actor, at, now = Date.now(), versions, disabled = false, onEdit, onSelectVersion }: Props = $props();
  let pending = $state(false);
  let error = $state("");
  const locked = $derived(disabled || pending);
  const disabledTitle = $derived(t("Wait for the current work to finish before changing history."));
  const hasVersions = $derived(Boolean(versions && versions.count > 1));
  const hasMeta = $derived(
    Boolean(at) || (actor !== "twin" && (Boolean(onEdit) || hasVersions)),
  );

  $effect(() => {
    text;
    versions?.variantId;
    error = "";
  });

  async function selectVersion(index: number): Promise<void> {
    const variantId = versions?.variants[index];
    if (locked || !variantId || !onSelectVersion) return;
    pending = true;
    error = "";
    try {
      if (!(await onSelectVersion(variantId))) error = t("Could not switch versions. Try again.");
    } catch {
      error = t("Could not switch versions. Try again.");
    } finally {
      pending = false;
    }
  }
</script>

<div class="msg user" class:is-twin={actor === "twin"} data-actor={actor ?? "user"}>
  <div class="message-content">
    {#if actor === "twin"}
      <TwinBlob>
        <div class="twin-message-head">
          <TwinCharacter state="ready" compact size={20} />
          <span class="twin-message-badge">{t("Your Twin")}</span>
        </div>
        <div class="bubble is-twin-bubble">{text}</div>
      </TwinBlob>
    {:else}
      <div class="bubble">{text}</div>
    {/if}
    {#if hasMeta}
      <div class="msg-meta" class:is-pinned={hasVersions}>
        {#if actor !== "twin" && (onEdit || hasVersions)}
          <div class="message-actions">
            {#if versions && versions.count > 1}
              <div class="message-versions" role="group" aria-label={t("Message versions")}>
                <button
                  class="st-icon-btn history-button"
                  type="button"
                  disabled={locked || versions.index === 0}
                  data-tooltip={disabled ? disabledTitle : t("Previous version")}
                  aria-label={t("Previous version")}
                  onclick={() => selectVersion(versions!.index - 1)}
                >
                  <span class="previous"><Icon name="chevron-right" size={13} /></span>
                </button>
                <span class="version-count" aria-label={t("Version {0} of {1}", [versions.index + 1, versions.count])}>
                  {versions.index + 1}/{versions.count}
                </span>
                <button
                  class="st-icon-btn history-button"
                  type="button"
                  disabled={locked || versions.index + 1 >= versions.count}
                  data-tooltip={disabled ? disabledTitle : t("Next version")}
                  aria-label={t("Next version")}
                  onclick={() => selectVersion(versions!.index + 1)}
                >
                  <Icon name="chevron-right" size={13} />
                </button>
              </div>
            {/if}
            {#if onEdit}
              <button
                class="st-icon-btn history-button edit-message"
                type="button"
                disabled={locked}
                data-tooltip={disabled ? disabledTitle : t("Edit message")}
                aria-label={t("Edit message")}
                onclick={() => {
                  if (!locked) onEdit?.(text);
                }}
              >
                <Icon name="edit" size={13} />
              </button>
            {/if}
          </div>
        {/if}
        {#if at}
          <time class="msg-time" datetime={at} data-tooltip={timeTitle(at, new Date(now))}>
            {relativeTime(at, new Date(now))}
          </time>
        {/if}
      </div>
    {/if}
    {#if error}<p class="st-error" role="alert">{error}</p>{/if}
  </div>
</div>

<style>
  .msg.user {
    display: flex;
    justify-content: flex-end;
  }

  .message-content {
    display: flex;
    flex-direction: column;
    align-items: flex-end;
    min-width: 0;
    max-width: 82%;
  }

  .bubble {
    position: relative;
    padding: 8px 14px 8px 15px;
    border-radius: 4px 14px 14px 4px;
    background: linear-gradient(180deg, rgba(240, 239, 237, 0.048), rgba(240, 239, 237, 0.022));
    box-shadow:
      inset 0 1px 0 rgba(240, 239, 237, 0.07),
      inset 2px 0 12px -6px color-mix(in srgb, var(--primary) 35%, transparent),
      0 2px 10px rgba(0, 0, 0, 0.18);
    color: var(--text);
    font-size: calc(14.5px * var(--text-scale, 1));
    line-height: 1.55;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    text-wrap: pretty;
  }

  .bubble::before {
    position: absolute;
    top: 0;
    bottom: 0;
    left: 0;
    width: 2.5px;
    border-radius: 4px 0 0 4px;
    background: var(--primary);
    content: "";
  }

  .bubble.is-twin-bubble {
    padding: 0;
    border-radius: 0;
    background: transparent;
    box-shadow: none;
    color: rgba(248, 245, 255, 0.98);
  }

  .bubble.is-twin-bubble::before {
    display: none;
  }

  .twin-message-head {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    margin-bottom: 6px;
  }

  .twin-message-badge {
    font-size: 11.5px;
    font-weight: 600;
    letter-spacing: 0.02em;
    color: rgba(226, 212, 255, 0.92);
  }

  .msg-meta {
    display: flex;
    align-items: center;
    justify-content: flex-end;
    gap: 6px;
    min-height: 22px;
    margin-top: 3px;
    opacity: 0;
    transition: opacity 140ms var(--ease);
  }

  .msg-meta.is-pinned,
  .msg.user:hover .msg-meta,
  .msg.user:focus-within .msg-meta {
    opacity: 1;
  }

  @media (pointer: coarse) {
    .msg-meta {
      opacity: 1;
    }
  }

  .msg-time {
    color: var(--muted);
    font-size: 11.5px;
    font-variant-numeric: tabular-nums;
    line-height: 1.3;
  }

  .message-actions,
  .message-versions {
    display: flex;
    align-items: center;
    justify-content: flex-end;
    gap: 4px;
  }

  .history-button {
    width: 24px;
    height: 24px;
  }

  .history-button:disabled {
    opacity: 0.45;
    cursor: default;
  }

  .previous {
    display: grid;
    transform: rotate(180deg);
  }

  .version-count {
    min-width: 3ch;
    color: var(--muted);
    text-align: center;
    font-size: 11.5px;
    font-variant-numeric: tabular-nums;
  }
</style>
