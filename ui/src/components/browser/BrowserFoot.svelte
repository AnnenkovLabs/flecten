<script lang="ts">
  import type { BrowserState } from "../../../../shared/browser";
  import { requestAction } from "../../lib/browser/requests";
  import { stepText } from "../../lib/browser/steps";
  import type { BrowserStore } from "../../lib/browser/store.svelte";
  import { t } from "../../lib/i18n.svelte";
  import BrowserLogs from "./BrowserLogs.svelte";

  /** Under the page: what the agent asks or does, who has control, and the DevTools drawer. */
  let { store, state: browser }: { store: BrowserStore; state: BrowserState } = $props();

  let controlButton = $state<HTMLButtonElement>();
  let nudged = $state(false);
  let drawer = $state<"console" | "network" | null>(null);

  const sessionId = $derived(browser.sessionId);
  const devtools = $derived(browser.mode === "devtools");
  const mine = $derived(browser.control === "person");
  const pageId = $derived(browser.pages.find((page) => page.active)?.id ?? 0);

  export function focusControl(): void {
    controlButton?.focus();
  }

  let settle: ReturnType<typeof setTimeout> | undefined;

  /** Shows where to press when the person clicks a page the agent drives. */
  export function nudge(): void {
    clearTimeout(settle);
    nudged = false;
    requestAnimationFrame(() => (nudged = true));
    settle = setTimeout(() => (nudged = false), 700);
  }

  function toggleControl(): void {
    if (mine) void store.run({ action: "control", sessionId, holder: "agent" });
    else void store.take(sessionId);
  }

  /** While something is asked, the button is named as the card's is. */
  const label = $derived.by(() => {
    if (mine) return browser.handoff ? t("Done, continue") : t("Give control back");
    return browser.handoff ? requestAction(browser.handoff.kind) : t("Take control");
  });
</script>

{#if browser.handoff}
  {@const id = browser.handoff.id}
  <div class="handoff" role="status">
    <p>{browser.handoff.text}</p>
    <div class="choices">
      {#if !mine}
        <button class="st-btn st-btn--quiet" type="button" onclick={() => void store.run({ action: "decline", sessionId, id })}>
          {t("I can't do this")}
        </button>
      {/if}
      {@render control("st-btn st-btn--primary")}
    </div>
  </div>
{/if}
<!-- Under an open request the bar above already says everything. -->
{#if !browser.handoff || mine || devtools}
  <div class="foot">
    {#if mine}
      <span class="step is-mine" role="status">
        {browser.agentWaits ? t("You control the browser. The agent is waiting.") : t("You control the browser")}
      </span>
    {:else}
      <span class="step">{browser.step && !browser.handoff ? stepText(browser.step) : ""}</span>
    {/if}
    {#if devtools}
      {#each ["console", "network"] as const as source (source)}
        <button
          class="log-toggle"
          type="button"
          aria-expanded={drawer === source}
          aria-controls="browser-logs"
          onclick={() => (drawer = drawer === source ? null : source)}
        >
          {source === "console" ? t("Console") : t("Network")}
        </button>
      {/each}
    {/if}
    {#if !browser.handoff}
      {@render control(`st-btn st-btn--sm${mine ? " st-btn--primary" : ""}`)}
    {/if}
  </div>
{/if}
{#if devtools && drawer}
  <BrowserLogs {store} {sessionId} source={drawer} {pageId} />
{/if}

{#snippet control(look: string)}
  <button bind:this={controlButton} class={[look, "control", { nudged }]} type="button" onclick={toggleControl}>
    {label}
  </button>
{/snippet}

<style>
  .handoff {
    display: flex;
    flex: none;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px 16px;
    padding: 10px 12px;
    border-top: 1px solid color-mix(in srgb, var(--primary) 45%, transparent);
    background: var(--surface);
  }

  .handoff p {
    flex: 1 1 220px;
    min-width: 0;
    color: var(--text);
    font-size: 13px;
    line-height: 1.45;
    overflow-wrap: anywhere;
    user-select: text;
  }

  .choices {
    display: flex;
    gap: 8px;
    margin-left: auto;
  }

  .foot {
    display: flex;
    flex: none;
    align-items: center;
    gap: 2px;
    min-height: 40px;
    padding: 4px 8px 6px 12px;
  }

  .foot .control {
    margin-left: 6px;
  }

  .control.nudged {
    animation: nudge 600ms var(--ease);
  }

  @keyframes nudge {
    from {
      box-shadow: 0 0 0 0 color-mix(in srgb, var(--primary) 80%, transparent);
    }
    to {
      box-shadow: 0 0 0 9px transparent;
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .control.nudged {
      animation: none;
      outline: 2px solid var(--primary);
      outline-offset: 2px;
    }
  }

  .step {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    color: var(--muted);
    font-size: 12px;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .step.is-mine {
    color: var(--text-2);
  }

  .log-toggle {
    height: 24px;
    padding: 0 8px;
    border-radius: calc(5px * var(--round));
    color: var(--muted);
    font-size: 12px;
  }

  .log-toggle:hover {
    color: var(--text);
  }

  .log-toggle[aria-expanded="true"] {
    background: var(--raised);
    color: var(--text);
  }
</style>
