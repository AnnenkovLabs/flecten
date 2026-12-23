<script lang="ts">
  import { t } from "../lib/i18n.svelte";
  import { splitMessageImages } from "../lib/message-images";
  import { isOwnWords, type MessageActor, type MessageImage, type MessageVersions } from "../lib/message-types";
  import { relativeTime, timeTitle } from "../lib/ui-polish";
  import { getContext } from "svelte";
  import { type CommandSource, commandsKey, commandTag } from "../lib/composer/command-tag";
  import { formattedDoc } from "../lib/composer/prompt-document";
  import PlainText from "./composer/PlainText.svelte";
  import RichText from "./composer/RichText.svelte";
  import ChatMessage from "./ChatMessage.svelte";
  import SendSelection from "./lines/SendSelection.svelte";
  import Icon from "./Icon.svelte";
  import TwinBlob from "./twin/TwinBlob.svelte";
  import TwinCharacter from "./twin/TwinCharacter.svelte";

  interface Props {
    text: string;
    images?: readonly MessageImage[] | undefined;
    actor?: MessageActor | undefined;
    orchestrator?: string | undefined;
    /** Search landed in this message. */
    reveal?: boolean;
    at?: string | undefined;
    now?: number;
    versions?: MessageVersions | undefined;
    disabled?: boolean;
    onEdit?: ((text: string) => void) | undefined;
    onSelectVersion?: ((variantId: string) => Promise<boolean>) | undefined;
    onOpenImage?: ((images: readonly MessageImage[], index: number) => void) | undefined;
  }

  let {
    text,
    images,
    actor,
    orchestrator,
    reveal = false,
    at,
    now = Date.now(),
    versions,
    disabled = false,
    onEdit,
    onSelectVersion,
    onOpenImage,
  }: Props = $props();
  let pending = $state(false);
  let error = $state("");
  const locked = $derived(disabled || pending);
  const disabledTitle = $derived(t("Wait for the current work to finish before changing history."));
  const hasVersions = $derived(Boolean(versions && versions.count > 1));
  const hasMeta = $derived(
    Boolean(at) || (isOwnWords(actor) && (Boolean(onEdit) || hasVersions)),
  );
  const parsed = $derived(splitMessageImages(text, images));
  const rich = $derived(formattedDoc(text));
  const commands = getContext<CommandSource | undefined>(commandsKey);
  const command = $derived(commandTag(text, commands?.() ?? []));

  function openByPath(path: string): void {
    const index = parsed.gallery.findIndex((image) => image.path === path);
    if (index >= 0) onOpenImage?.(parsed.gallery, index);
  }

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

{#snippet messageBody()}
  {#if rich}<RichText doc={rich} {command} onImage={openByPath} />{/if}{#each rich ? [] : parsed.segments as segment, idx (idx)}
    {#if segment.kind === "text"}
      <PlainText text={segment.text} command={idx === 0 ? command : null} />
    {:else}
      <button
        class="msg-image-chip"
        type="button"
        data-image-label={segment.image.label}
        data-tooltip={segment.image.name && segment.image.name !== segment.image.label
          ? `${segment.image.name} · ${t("Click to inspect")}`
          : t("Click to inspect")}
        aria-label={t("Inspect {0}", [segment.image.label])}
        onclick={() => onOpenImage?.(parsed.gallery, segment.index)}
      >
        <Icon name="image" size={13} />
        <span class="msg-image-label">{segment.image.label}</span>
      </button>
    {/if}
  {/each}{#if parsed.trailing.length > 0}
    <span class="msg-image-strip" class:is-standalone={!rich && parsed.segments.length === 0}>
      {#each parsed.trailing as entry (entry.index)}
        <button
          class="msg-image-chip"
          type="button"
          data-image-label={entry.image.label}
          data-tooltip={entry.image.name && entry.image.name !== entry.image.label
            ? `${entry.image.name} · ${t("Click to inspect")}`
            : t("Click to inspect")}
          aria-label={t("Inspect {0}", [entry.image.label])}
          onclick={() => onOpenImage?.(parsed.gallery, entry.index)}
        >
          <Icon name="image" size={13} />
          <span class="msg-image-label">{entry.image.label}</span>
        </button>
      {/each}
    </span>
  {/if}
{/snippet}

{#if actor === "agent"}
<ChatMessage {text} from={orchestrator} {at} {now} {reveal} />
{:else}
<div class="msg user" class:is-twin={actor === "twin"} data-actor={actor ?? "user"}>
  <div class="message-content">
    {#if actor === "twin"}
      <TwinBlob>
        <div class="twin-message-head">
          <TwinCharacter state="ready" compact size={20} />
          <span class="twin-message-badge">{t("Your Twin")}</span>
        </div>
        <div class="bubble is-twin-bubble">{@render messageBody()}</div>
      </TwinBlob>
    {:else}
      <div class="bubble">{@render messageBody()}</div>
    {/if}
    {#if hasMeta}
      <div class="msg-meta" class:is-pinned={hasVersions}>
        {#if isOwnWords(actor) && (onEdit || hasVersions)}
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
        <SendSelection/>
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
{/if}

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
    max-width: min(100%, max(82%, 280px));
  }

  .bubble {
    position: relative;
    /* A wide table or code line scrolls inside the bubble instead of widening the thread. */
    max-width: 100%;
    padding: 8px 14px 8px 15px;
    border-radius: 4px calc(14px * var(--round)) calc(14px * var(--round)) 4px;
    background: color-mix(in srgb, var(--raised) 76%, var(--surface));
    box-shadow: inset 0 0 0 1px var(--line);
    color: var(--text);
    font-size: calc(15px * var(--text-scale, 1));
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

  .msg-image-chip {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    max-width: min(240px, 100%);
    margin: 1px 2px;
    padding: 1px 8px 1px 6px;
    border-radius: calc(6px * var(--round));
    background: color-mix(in srgb, var(--primary) 11%, var(--raised));
    box-shadow: inset 0 0 0 1px color-mix(in srgb, var(--primary) 28%, var(--line-strong));
    color: var(--text);
    font-size: 0.875em;
    font-weight: 500;
    line-height: 1.45;
    vertical-align: baseline;
    cursor: pointer;
    transition:
      background var(--t-touch) var(--ease),
      box-shadow var(--t-touch) var(--ease),
      transform var(--t-touch) var(--ease);
  }

  .msg-image-chip :global(svg) {
    flex: none;
    color: var(--primary);
  }

  .msg-image-chip:hover {
    background: color-mix(in srgb, var(--primary) 20%, var(--raised-hover));
    box-shadow: inset 0 0 0 1px color-mix(in srgb, var(--primary) 54%, var(--line-strong));
  }

  .msg-image-chip:active {
    transform: scale(0.96);
  }

  .msg-image-chip:focus-visible {
    outline: 2px solid var(--primary);
    outline-offset: 2px;
  }

  .bubble.is-twin-bubble .msg-image-chip {
    background: rgba(255, 255, 255, 0.14);
    box-shadow: inset 0 0 0 1px rgba(255, 255, 255, 0.28);
    color: rgba(255, 255, 255, 0.98);
  }

  .bubble.is-twin-bubble .msg-image-chip :global(svg) {
    color: rgba(255, 255, 255, 0.9);
  }

  .bubble.is-twin-bubble .msg-image-chip:hover {
    background: rgba(255, 255, 255, 0.22);
    box-shadow: inset 0 0 0 1px rgba(255, 255, 255, 0.45);
  }

  .msg-image-label {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .msg-image-strip {
    display: flex;
    flex-wrap: wrap;
    gap: 5px;
    margin-top: 6px;
  }

  .msg-image-strip.is-standalone {
    margin-top: 0;
  }

  @media (prefers-reduced-motion: reduce) {
    .msg-image-chip { transition: none; }
    .msg-image-chip:active { transform: none; }
  }

  .twin-message-head {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    margin-bottom: 6px;
  }

  .twin-message-badge {
    font-size: 12px;
    font-weight: 600;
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

  @media (prefers-reduced-motion: reduce) { .msg-meta { transition: none; } }

  @media (hover: none), (pointer: coarse) {
    .msg-meta {
      opacity: 1;
    }
  }

  .msg-time {
    color: var(--muted);
    font-size: 12px;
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
    width: max(28px, var(--control-sm-h));
    height: max(28px, var(--control-sm-h));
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
    font-size: 12px;
    font-variant-numeric: tabular-nums;
  }
</style>
