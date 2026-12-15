<script lang="ts">
  import { overlayPresence } from "../../lib/overlay-presence";
  import { onMount } from "svelte";
  import type { TwinActivity } from "../../../../shared/twin-activity";
  import { i18n, t } from "../../lib/i18n.svelte";
  import type { TwinView } from "../../lib/run/twin-view.svelte";
  import type { TwinEmotion, TwinState } from "../../lib/twin/pose";
  import { twinPrivacy } from "../../lib/twin/privacy.svelte";
  import Icon from "../Icon.svelte";
  import TwinCharacter from "./TwinCharacter.svelte";
  import "./twin-work.css";

  interface Props {
    view: TwinView;
    enabled?: boolean;
    hidden?: boolean;
    onOpenTwin?: (() => void) | undefined;
    onOpenModels?: (() => void) | undefined;
  }

  let { view, enabled = false, hidden = false, onOpenTwin, onOpenModels }: Props = $props();

  const popoverId = $props.id();
  let popover = $state<HTMLDivElement | undefined>();
  let open = $state(false);
  let hovered = $state(false);
  let rootEl = $state<HTMLDivElement | null>(null);
  let triggerEl = $state<HTMLButtonElement | null>(null);
  let dialogueEl = $state<HTMLDivElement | null>(null);
  let character = $state<TwinCharacter | undefined>(undefined);

  const latest = $derived(view.latest);
  const visible = $derived(!hidden && (Boolean(latest) || enabled));

  function stateLabel(activity: TwinActivity | undefined): string {
    if (!activity) return t("Ready to represent you");
    switch (activity.state) {
      case "disabled":
      case "cancelled":
        return t("Twin paused");
      case "running":
        return t("Twin is checking your standards");
      case "pass":
        return activity.phase === "final"
          ? t("Twin accepted the result")
          : t("Ready to represent you");
      case "revise":
        return activity.phase === "prepare"
          ? t("Ready to represent you")
          : t("Twin asked for a revision");
      case "ask_user":
        return t("Twin needs your decision");
      case "exhausted":
        return t("Twin stopped a repeating loop");
      case "error":
        return t("Twin could not confirm the result");
    }
  }

  function phaseLabel(activity: TwinActivity): string {
    switch (activity.phase) {
      case "prepare":
        return t("Before work");
      case "checkpoint":
        return t("At a checkpoint");
      case "final":
        return t("Before delivery");
      case "question":
        return t("Answer to Worker");
    }
  }

  const characterState = $derived.by<TwinState>(() => {
    if (!latest) return "idle";
    switch (latest.state) {
      case "running":
        return "learning";
      case "pass":
        return "ready";
      case "revise":
      case "ask_user":
        return "answer";
      default:
        return "idle";
    }
  });

  const characterEmotion = $derived.by<TwinEmotion>(() => {
    if (!latest) return "calm";
    if (latest.state === "error" || latest.state === "exhausted") return "worried";
    if (latest.state === "pass") return "pleased";
    if (latest.state === "revise") {
      return latest.emotion === "furious" ? "furious" : "angry";
    }
    return latest.emotion;
  });

  const statusText = $derived(stateLabel(latest));
  const tooltipText = $derived(
    latest && latest.corrections > 0
      ? `Twin · ${statusText} · ${t("Corrections: {0}", [latest.corrections])}`
      : `Twin · ${statusText}`,
  );
  const tone = $derived(
    latest?.state === "error" || latest?.state === "exhausted"
      ? "error"
      : latest?.state === "revise"
        ? "warn"
        : latest?.state === "pass"
          ? "ok"
          : latest?.state === "running"
            ? "live"
            : "idle",
  );

  function closePopover(restoreFocus = false): void {
    if (!open) return;
    open = false;
    if (restoreFocus) triggerEl?.focus({ preventScroll: true });
  }

  $effect(() => {
    if (!visible && open) open = false;
  });

  $effect(() => {
    if (open) popover?.focus({ preventScroll: true });
  });

  $effect(() => {
    if (!open || !dialogueEl) return;
    void view.items.length;
    dialogueEl.scrollTop = dialogueEl.scrollHeight;
  });

  onMount(() => {
    let lastLook = 0;
    const onPointerMove = (event: PointerEvent): void => {
      if (!visible) return;
      const now = performance.now();
      if (now - lastLook < 33) return;
      lastLook = now;
      character?.lookAt(event.clientX, event.clientY);
    };
    const onPointerOut = (event: MouseEvent): void => {
      if (event.relatedTarget === null) character?.resetLook();
    };
    const onBlur = (): void => {
      hovered = false;
      character?.resetLook();
    };
    const onOutside = (event: Event): void => {
      if (!open || !rootEl) return;
      if (event.target instanceof Node && rootEl.contains(event.target)) return;
      closePopover(false);
    };
    const onKeydown = (event: KeyboardEvent): void => {
      if (!open || event.key !== "Escape") return;
      event.preventDefault();
      event.stopPropagation();
      closePopover(true);
    };
    window.addEventListener("pointermove", onPointerMove, { passive: true });
    window.addEventListener("mouseout", onPointerOut, { passive: true });
    window.addEventListener("blur", onBlur);
    window.addEventListener("pointerdown", onOutside, true);
    window.addEventListener("focusin", onOutside, true);
    window.addEventListener("keydown", onKeydown, true);
    return () => {
      window.removeEventListener("pointermove", onPointerMove);
      window.removeEventListener("mouseout", onPointerOut);
      window.removeEventListener("blur", onBlur);
      window.removeEventListener("pointerdown", onOutside, true);
      window.removeEventListener("focusin", onOutside, true);
      window.removeEventListener("keydown", onKeydown, true);
    };
  });
</script>

{#if visible}
  <div
    class="twin-perch"
    data-testid="twin-work"
    data-state={latest?.state ?? "idle"}
    data-privacy={twinPrivacy.mode}
    data-open={open ? "true" : undefined}
    bind:this={rootEl}
  >
    {#if open}
      <div
        class="twin-popover inline-popover" transition:overlayPresence
        id={popoverId}
        bind:this={popover}
        tabindex="-1"
        role="dialog"
        aria-label={t("Twin details")}
        data-testid="twin-popover"
      >
        <header class="twin-popover-head">
          <div class="twin-popover-title">
            <strong>Twin</strong>
            <span class="work-status" data-tone={tone} role="status">{statusText}</span>
          </div>
          <div class="twin-popover-actions">
            {#if latest}
              <span class="work-round">{t("Corrections: {0}", [latest.corrections])}</span>
            {/if}
            {#if onOpenModels}
              <button
                class="popover-icon-btn"
                type="button"
                aria-label={t("Twin model settings")}
                data-tooltip={t("Twin model settings")}
                onclick={() => {
                  closePopover(false);
                  onOpenModels();
                }}
              >
                <Icon name="settings" size={14} />
              </button>
            {/if}
            {#if onOpenTwin}
              <button
                class="popover-icon-btn"
                type="button"
                aria-label={t("Open Twin")}
                data-tooltip={t("Open Twin")}
                onclick={() => {
                  closePopover(false);
                  onOpenTwin();
                }}
              >
                <Icon name="spark" size={14} />
              </button>
            {/if}
            <button
              class="popover-icon-btn"
              type="button"
              aria-label={t("Close")}
              onclick={() => closePopover(true)}
            >
              <Icon name="x" size={14} />
            </button>
          </div>
        </header>

        {#if view.items.length === 0}
          <div class="twin-popover-empty">
            <p>{t("Representing your intent to the Worker")}</p>
            {#if onOpenModels}
              <button
                class="popover-action-btn"
                type="button"
                onclick={() => {
                  closePopover(false);
                  onOpenModels();
                }}
              >
                {t("Configure Twin model")}
              </button>
            {/if}
          </div>
        {:else}
          <div
            class="work-dialogue"
            aria-label={t("Twin and Worker conversation")}
            bind:this={dialogueEl}
          >
            {#each view.items as activity, index (index)}
              <article class:is-error={activity.state === "error"}>
                <header>
                  <strong>{phaseLabel(activity)}</strong>
                  <span>{stateLabel(activity)}</span>
                </header>
                {#if activity.voice}
                  <blockquote>{activity.voice}</blockquote>
                {/if}
                {#if activity.state === "error" && onOpenModels}
                  <div class="work-error-actions">
                    <button
                      class="popover-action-btn"
                      type="button"
                      onclick={() => {
                        closePopover(false);
                        onOpenModels();
                      }}
                    >
                      {t("Configure Twin model")}
                    </button>
                  </div>
                {/if}
                {#if activity.instructions}
                  <details>
                    <summary>{t("Instructions to Worker")}</summary>
                    <p>{activity.instructions}</p>
                  </details>
                {/if}
                {#if activity.usage}
                  <p class="work-meta">
                    {activity.provider} / {activity.model} · {t("Input: {0} tokens · Output: {1} tokens", [
                      activity.usage.input.toLocaleString(i18n.locale),
                      activity.usage.output.toLocaleString(i18n.locale),
                    ])}
                  </p>
                {/if}
              </article>
            {/each}
          </div>
        {/if}
      </div>
    {/if}

    <button
      class="twin-perch-trigger"
      class:is-open={open}
      type="button"
      bind:this={triggerEl}
      aria-label={tooltipText}
      aria-haspopup="dialog"
      aria-expanded={open}
      aria-controls={open ? popoverId : undefined}
      data-tooltip={open ? undefined : tooltipText}
      onpointerenter={() => (hovered = true)}
      onpointerleave={() => (hovered = false)}
      onclick={() => {
        character?.poke();
        open = !open;
      }}
    >
      <span class="twin-perch-figure">
        <TwinCharacter
          bind:this={character}
          state={characterState}
          emotion={characterEmotion}
          privacy={twinPrivacy.mode}
          animated={true}
          seated={true}
          {hovered}
          ignorePower={Boolean(latest)}
          size={96}
          controls={false}
        />
      </span>
    </button>
  </div>
{/if}
