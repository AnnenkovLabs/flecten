<script lang="ts">
  import { tick } from "svelte";
  import { t } from "../lib/i18n.svelte";
  import type { SendMode } from "../lib/composer/types";
  import type { ContextView } from "../lib/context-meter.svelte";
  import { themeState } from "../lib/theme.svelte";
  import type { Difficulty } from "../../../shared/difficulty";
  import { difficultyOptions } from "../lib/composer/difficulty-options";
  import type { ProviderInfo, ReasoningChoice } from "../lib/types";
  import { phone } from "../lib/phone.svelte";
  import { light, type SendAct } from "../lib/themes/flexure/light";
  import GitBar from "./git/GitBar.svelte";
  import Icon from "./Icon.svelte";
  import ModelPicker from "./ModelPicker.svelte";
  import MorphIcon from "./MorphIcon.svelte";
  import ContextMeter from "./composer/ContextMeter.svelte";
  import ComposerSelect from "./composer/ComposerSelect.svelte";
  import "./composer/composer-bar.css";

  interface Props {
    lineChat?: boolean;
    /** The start screen names the project and the branch itself. */
    hero?: boolean;
    /** What Enter does while the agent works. */
    sendMode?: SendMode;
    running: boolean;
    isTalker: boolean;
    stopping: boolean;
    canContinue: boolean;
    controlCooldown: boolean;
    onContinue: () => void;
    hasDraft: boolean;
    canSend: boolean;
    voiceSupported: boolean;
    voiceListening: boolean;
    voicePending?: boolean;
    voiceActive: boolean;
    voiceStatus: string;
    voiceProvider: string;
    context: ContextView;
    onCompact?: ((focus?: string) => void) | undefined;
    providers: ProviderInfo[];
    provider: string;
    model: string;
    reasoning: ReasoningChoice;
    difficulty: Difficulty;
    variant?: string | undefined;
    onSend: (mode: SendMode) => void;
    onAttach: () => void;
    onVoiceStart: () => void;
    onVoiceStop: () => void;
    onVoiceCancel: () => void;
    onModelSelect: (provider: string, model: string) => void;
    onReasoningChange: (value: ReasoningChoice) => void;
    onDifficultyChange: (value: Difficulty) => void;
    onVariantChange: (value: string | undefined) => void;
    onStop: () => void;
    editing?: boolean;
    editPending?: boolean;
    /** Why nothing can be sent: the computer of this folder is out of reach. */
    offline?: string | undefined;
  }

  let {
    running,
    isTalker,
    stopping,
    canContinue,
    controlCooldown,
    onContinue,
    hasDraft,
    canSend,
    voiceSupported,
    voiceListening,
    voicePending = false,
    voiceActive,
    voiceStatus,
    voiceProvider,
    lineChat = false,
    hero = false,
    sendMode = "queue",
    context,
    onCompact,
    providers,
    provider,
    model,
    reasoning,
    difficulty,
    variant,
    onSend,
    onAttach,
    onVoiceStart,
    onVoiceStop,
    onVoiceCancel,
    onModelSelect,
    onReasoningChange,
    onDifficultyChange,
    onVariantChange,
    onStop,
    editing = false,
    editPending = false,
    offline,
  }: Props = $props();

  const action = $derived(
    editing
      ? "save"
      : running && !(lineChat && hasDraft)
        ? "stop"
        : canContinue && !hasDraft
          ? "continue"
          : "send",
  );
  const split = $derived(action === "stop" && hasDraft);
  const actionLabel = $derived({
    save: t("Save & send"),
    stop: stopping ? t("Force stop") : t("Stop"),
    continue: t("Continue"),
    send: t("Send"),
  }[action]);
  const actionTooltip = $derived(
    offline && action !== "stop" ? offline : action === "stop"
      ? stopping
        ? t("Waiting for the current step to finish. Click again to stop immediately")
        : t("Stop after the current response or command")
      : action === "continue"
        ? t("Continue the task where it stopped without starting over")
        : editPending ? t("Saving…") : actionLabel,
  );
  /** Flexure keeps only the text in the field: the settings of the chat lie under it. */
  const flexure = $derived(themeState.current === "flexure");
  const below = $derived(flexure && !lineChat && !phone.current);
  /** The one button that carries the light: what Enter or the next press does. */
  const lit = $derived(
    voiceListening ? "voice" : !split ? "primary" : isTalker || sendMode === "steer" ? "steer" : "queue",
  );
  const act = $derived<SendAct>(
    lit === "voice" ? "voice" : lit === "queue" ? "queue" : lit === "steer" ? "send" : action === "stop" ? "stop"
      : action === "continue" || canSend ? "send" : "idle",
  );
  $effect(() => {
    if (flexure) light.act(act);
  });

  let primary = $state<HTMLButtonElement>();
  let followups = $state<HTMLDivElement>();

  $effect.pre(() => {
    if (split) return;
    const focused = document.activeElement;
    if (!followups?.contains(focused)) return;
    void tick().then(() => {
      if (document.activeElement === focused || document.activeElement === document.body) {
        primary?.focus({ preventScroll: true });
      }
    });
  });

  const voiceTitle = $derived(
    !voiceSupported
      ? t("Audio recording is unavailable. Check microphone access.")
      : voiceActive
        ? t("{0}{1}. Escape cancels", [voiceStatus, voiceProvider ? ` · ${voiceProvider}` : ""])
        : running
          ? t("Voice input is unavailable while the agent is working")
          : t("Voice input"),
  );
</script>

{#snippet glow(on: typeof lit)}
  {#if flexure && lit === on}<canvas class="send-light" aria-hidden="true" {@attach light.button}></canvas>{/if}
{/snippet}
{#snippet settings()}
  <ModelPicker
    {providers}
    {provider}
    {model}
    {reasoning}
    {variant}
    {context}
    onCompact={onCompact ? () => onCompact() : undefined}
    disabled={running || editPending}
    listenOpenRequests
    onSelect={onModelSelect}
    {onReasoningChange}
    {onVariantChange}
  />
  <ComposerSelect label={t("Difficulty")} value={difficulty} options={difficultyOptions()}
    iconOnly={difficulty === "standard"} disabled={running || editPending} onChange={onDifficultyChange} />
{/snippet}
{#snippet meter()}
  {#if !lineChat && (context.used > 0 || context.compacting)}<ContextMeter view={context} {running} {onCompact} />{/if}
{/snippet}

<div class="composer-bar" data-act={flexure ? act : undefined} class:has-draft={hasDraft}>
  <div class="composer-left">
    <button
      class="attach"
      type="button"
      aria-label={t("Attach files")}
      data-tooltip={t("Attach files, folders, images, or PDFs")}
      onclick={onAttach}
      disabled={editPending}
    >
      <Icon name={lineChat || themeState.current !== "default" ? "plus" : "attachment"} size={lineChat ? 18 : 15} />
    </button>
    {#if !lineChat && !below}{@render settings()}{/if}
  </div>
  <div class="composer-right">
    {#if !below}{@render meter()}{/if}
    <div class="composer-voice-cancel" class:is-revealed={voiceActive} inert={!voiceActive} aria-hidden={!voiceActive ? true : undefined}>
      <button class="voice-cancel" type="button" aria-label={t("Cancel")}
        data-tooltip={t("Cancel voice input (Escape)")} onclick={onVoiceCancel}>
        <Icon name="x" size={15} />
      </button>
    </div>
    <button
      class="voice"
      class:is-listening={voiceListening}
      type="button"
      aria-label={voiceListening ? t("Stop voice input") : t("Voice input")}
      aria-pressed={voiceListening}
      data-tooltip={voiceTitle}
      disabled={!voiceSupported || (running && !voiceActive) || voicePending || editPending}
      onclick={voiceListening ? onVoiceStop : onVoiceStart}
    >
      {@render glow("voice")}<MorphIcon name={voiceListening ? "stop" : "mic"} size={flexure ? 17 : 14} />
    </button>
    <div class="composer-action-set" class:composer-actions={action === "stop"} class:is-split={split}
      role={action === "stop" ? "group" : undefined} aria-label={action === "stop" ? t("Agent actions") : undefined}>
      <div class="composer-followups" bind:this={followups} inert={!split} aria-hidden={!split ? true : undefined}>
        <button class="queue-send" type="button" aria-label={t("Add to queue")} data-tooltip={offline ?? t("Queue: send when the current run finishes")}
          disabled={!canSend} onclick={() => onSend("queue")} class:is-lit={flexure && lit === "queue"}>{@render glow("queue")}<Icon name="tasks" size={16} /></button>
        <button class="steer-send" class:is-lit={flexure && lit === "steer"} type={isTalker ? "submit" : "button"} aria-label={t(isTalker ? "Send" : "Guide now")}
          data-tooltip={offline ?? t(isTalker ? "Send" : "Guide now: send at the next safe point")}
          disabled={!canSend} onclick={isTalker ? undefined : () => onSend("steer")}>
          {@render glow("steer")}<Icon name={isTalker ? "arrow-up" : "spark"} size={16} />
        </button>
      </div>
      <button
        bind:this={primary}
        class="composer-primary"
        class:stop={action === "stop"}
        class:send={action !== "stop"}
        class:continue={action === "continue"}
        class:is-stopping={action === "stop" && stopping}
        type={action === "stop" || action === "continue" ? "button" : "submit"}
        aria-label={actionLabel}
        data-tooltip={actionTooltip}
        disabled={action === "stop" ? controlCooldown : action === "continue" ? controlCooldown || voiceActive || Boolean(offline) : !canSend || editPending}
        onclick={action === "stop" ? onStop : action === "continue" ? onContinue : undefined}
      >
        {@render glow("primary")}<MorphIcon name={action === "stop" ? "stop" : action === "continue" ? "continue" : "arrow-up"} size={16} stroke={2} />
      </button>
    </div>
    {#if action === "stop"}
      <span class="sr-only" role="status">{stopping ? t("Stopping after the current step. Click again to stop it immediately.") : ""}</span>
    {/if}
  </div>
</div>
{#if below}
  <div class="composer-under">
    {#if !hero}<GitBar />{/if}
    <span class="composer-gap"></span>
    {@render settings()}
    {@render meter()}
  </div>
{/if}
