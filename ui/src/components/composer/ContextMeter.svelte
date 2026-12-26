<script lang="ts">
  import { t } from "../../lib/i18n.svelte";
  import { type ContextView, shortTokens } from "../../lib/context-meter.svelte";
  import { useChat } from "../../lib/run/chat-scope";
  import { controlCompaction } from "../../lib/run/intents";
  import { themeState } from "../../lib/theme.svelte";
  import FloatingMenu from "../FloatingMenu.svelte";
  import PrismContextVial from "../themes/PrismContextVial.svelte";
  import ContextUsageDetails from "./ContextUsageDetails.svelte";
  import "./context-meter.css";

  interface Props {
    view: ContextView;
    running: boolean;
    onCompact?: ((focus?: string) => void) | undefined;
  }

  let { view, running, onCompact }: Props = $props();
  const side = useChat();

  let open = $state(false);
  let focus = $state("");
  let button = $state<HTMLButtonElement | null>(null);

  const RADIUS = 7;
  const CIRCUMFERENCE = 2 * Math.PI * RADIUS;
  const dash = $derived(`${(Math.min(100, view.percent) / 100) * CIRCUMFERENCE} ${CIRCUMFERENCE}`);
  const label = $derived(`${view.percent}%`);
  const short = $derived(view.used === 0 || view.compactable === false);
  const title = $derived(
    view.compacting
      ? t("Compacting the chat")
      : view.window > 0
      ? t("Context: {0} of {1} ({2}%)", [shortTokens(view.used), shortTokens(view.window), view.percent])
      : t("Context"),
  );

  function toggle(): void {
    open = !open;
    if (open && onCompact) controlCompaction(side?.id, "check");
  }

  function compact(): void {
    if (short || view.compacting) return;
    onCompact?.(focus.trim() || undefined);
    focus = "";
    open = false;
  }

  function onKeydown(event: KeyboardEvent): void {
    if (event.key !== "Escape" || !open) return;
    event.preventDefault();
    event.stopPropagation();
    open = false;
    button?.focus();
  }
</script>

<div class="lh-context" data-level={view.level} class:is-compacting={view.compacting}>
  <button
    bind:this={button}
    class="lh-context-button"
    type="button"
    aria-haspopup="dialog"
    aria-expanded={open}
    aria-label={title}
    data-tooltip={title}
    onclick={toggle}
  >
    {#if themeState.current === "flexure"}<i class="lh-context-line" style:--used={`${Math.min(100, view.percent)}%`}></i>{:else}<svg class="lh-context-ring" viewBox="0 0 18 18" width="16" height="16" aria-hidden="true">
      <circle class="lh-context-track" cx="9" cy="9" r={RADIUS} />
      <circle class="lh-context-fill" cx="9" cy="9" r={RADIUS} stroke-dasharray={dash} />
    </svg>
    <span class="lh-context-label">{label}</span>{/if}
  </button>
  {#if open}
    {@const prismVial = themeState.current === "obsidian-prism"}
    <FloatingMenu anchor={button} label={t("Model context")} width={prismVial ? 436 : 340} maxHeight={560}
      class={prismVial ? "lh-context-pop is-prism-vial" : "lh-context-pop"} onClose={() => { open = false; }} onkeydown={onKeydown}>
      <div class:prism-context-layout={prismVial}>
        {#if prismVial}
          <PrismContextVial percent={view.percent} windowTokens={view.window} level={view.level} {running} />
        {/if}
        <div class="prism-context-body">
          <div class="lh-context-summary">
            <div class="lh-context-head">
              <strong>{t("Context")}</strong>
              <span>{t("{0} of {1} · {2}%", [shortTokens(view.used), shortTokens(view.window), view.percent])}</span>
            </div>
            {#if !prismVial}
              <div class="lh-context-bar" role="progressbar" aria-label={t("Context")}
                aria-valuenow={view.percent} aria-valuemin={0} aria-valuemax={100}>
                <span style:width={`${Math.min(100, view.percent)}%`}></span>
              </div>
            {/if}
            <p class="lh-context-note">{t("It compacts on its own when the chat gets too long for the model.")}</p>
          </div>
          {#if view.usage}
            <ContextUsageDetails details={view.usage} />
          {/if}
          {#if onCompact}
            <div class="lh-context-actions">
              <label class="lh-context-focus">
                <span>{t("What should the summary focus on?")}</span>
                <input
                  type="text"
                  bind:value={focus}
                  placeholder={t("e.g. database migration, skip test logs")}
                  onkeydown={(event) => {
                    if (event.isComposing || event.keyCode === 229) return;
                    if (event.key === "Enter") {
                      event.preventDefault();
                      compact();
                    }
                  }}
                />
              </label>
              <button class="lh-context-compact" type="button" onclick={compact} disabled={short || view.compacting}>
                {view.compacting ? t("Compacting…") : short ? t("The chat is still short") : running ? t("Compact before the next request") : t("Compact now")}
              </button>
            </div>
          {/if}
        </div>
      </div>
    </FloatingMenu>
  {/if}
</div>
