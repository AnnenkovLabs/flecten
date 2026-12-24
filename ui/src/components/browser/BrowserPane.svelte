<script lang="ts">
  import { untrack } from "svelte";
  import type { BrowserMode, LoginSource } from "../../../../shared/browser";
  import { drawKey, hasDrawing } from "../../lib/browser/draw";
  import { browserRequests } from "../../lib/browser/requests";
  import type { BrowserStore } from "../../lib/browser/store.svelte";
  import { profileName } from "../../lib/browser-library/logins";
  import { t } from "../../lib/i18n.svelte";
  import { toast } from "../../lib/toast.svelte";
  import BrowserAsk from "./BrowserAsk.svelte";
  import BrowserBar from "./BrowserBar.svelte";
  import BrowserFoot from "./BrowserFoot.svelte";
  import BrowserLogins from "./BrowserLogins.svelte";
  import BrowserSources from "./BrowserSources.svelte";
  import BrowserStart from "./BrowserStart.svelte";
  import BrowserView from "./BrowserView.svelte";
  import DrawFoot from "./DrawFoot.svelte";

  interface Props {
    store: BrowserStore;
    sessionId: string;
  }

  let { store, sessionId }: Props = $props();
  const requests = browserRequests();

  let root: HTMLDivElement;
  let bar = $state<BrowserBar>();
  let view = $state<BrowserView>();
  let foot = $state<BrowserFoot>();
  let visible = $state(false);
  let dialog = $state<{ source?: LoginSource | undefined } | null>(null);
  let sources = $state<LoginSource[]>([]);

  const browser = $derived(store.states[sessionId]);
  const open = $derived(browser?.status === "open");
  const mine = $derived(open && browser?.control === "person");
  const drawing = $derived(store.drawings[sessionId]);

  $effect(() => {
    const observer = new ResizeObserver(() => (visible = root.clientWidth > 0));
    observer.observe(root);
    return () => observer.disconnect();
  });

  $effect(() => {
    if (visible && store.needsReveal(sessionId)) untrack(() => store.markRevealed(sessionId));
  });

  $effect(() => {
    if (visible) untrack(() => void store.loadProfiles());
  });

  // Ready to type when the person opens an empty pane; a text they are writing keeps the focus.
  $effect(() => {
    if (!visible || !bar || (browser && browser.status !== "closed")) return;
    const focused = document.activeElement;
    const writing =
      focused instanceof HTMLElement &&
      (focused.isContentEditable || focused.tagName === "TEXTAREA" || focused.tagName === "INPUT");
    if (!writing) bar.focusAddress();
  });

  $effect(() => {
    if (!store.offerImport) return;
    untrack(() => {
      store
        .command({ action: "logins.sources" })
        .then((reply) => (sources = reply.sources ?? []))
        .catch(() => undefined);
    });
  });

  function openBrowser(mode: BrowserMode, options: OpenOptions = {}): void {
    void store.run({ action: "open", sessionId, mode, ...options });
  }

  type OpenOptions = { url?: string; profile?: string; extensions?: boolean };

  /** Another profile or no extensions is another browser; the runtime brings the page along. */
  function restart(options: OpenOptions): void {
    if (!browser) return;
    const profile = store.profiles.find((entry) => entry.id === options.profile);
    if (profile)
      toast.show(t("The open pages start again with the sign-ins of {0}.", [profileName(profile)]));
    openBrowser(browser.mode, { extensions: browser.extensions, ...options });
  }

  function go(url: string): void {
    if (open) void store.run({ action: "navigate", sessionId, to: "url", url });
    else openBrowser(browser?.mode ?? "browse", { url });
  }

  // Leaving the tab, the chat, the screen or closing the pane gives the page back to the
  // agent, unless it asked for something: the code may be in the mail, only Done finishes it.
  // A drawing stays for the same reason, so that nothing drawn is lost.
  // Another application in front changes no layout, so it is not leaving.
  $effect(() => {
    const chat = sessionId;
    if (!visible) return;
    return () => {
      const left = store.states[chat];
      if (left?.status !== "open") return;
      if (left.control === "paused") {
        const drawn = store.drawings[chat];
        if (drawn && !hasDrawing(drawn)) void store.resume(chat);
        return;
      }
      if (left.control !== "person" || left.handoff) return;
      void store.run({ action: "control", sessionId: chat, holder: "agent" });
      toast.show(t("The agent controls the browser again."));
    };
  });

  // A window that was reloaded lost the still picture of a page it had paused.
  $effect(() => {
    if (visible && browser?.control === "paused" && !drawing)
      untrack(() => void store.pause(sessionId));
  });

  $effect(() => {
    if (!mine || !view || store.focusWanted !== sessionId) return;
    store.focusWanted = null;
    view.focusPage();
  });

  /** Hands the page back with what was drawn on it. */
  function finish(): void {
    const page = browser?.pages.find((entry) => entry.active)?.url ?? "about:blank";
    void store.resume(sessionId, async (drawn) => {
      const say = await requests?.keep(sessionId, drawn, page);
      return say ?? (() => undefined);
    });
  }

  function discard(): void {
    if (!drawing) return;
    drawing.marks = [];
    drawing.text = "";
    finish();
  }

  function shortcuts(event: KeyboardEvent): void {
    if (!drawing) return;
    const meant = drawKey(event, event.target instanceof HTMLInputElement);
    if (!meant) return;
    event.preventDefault();
    event.stopPropagation();
    if (drawing.sending) return;
    if (meant === "undo") drawing.marks.pop();
    else if (meant === "continue") finish();
    else if (meant !== "escape") drawing.tool = meant;
    else if (drawing.asking) drawing.asking = false;
    else if (hasDrawing(drawing)) drawing.asking = true;
    else finish();
  }
</script>

<!-- svelte-ignore a11y_no_static_element_interactions (the shortcuts of drawing, wherever the focus is in the pane) -->
<div class="browser" bind:this={root} onkeydown={shortcuts}>
  <BrowserBar
    bind:this={bar}
    state={browser}
    profiles={store.profiles}
    onGo={go}
    onHistory={(to) => void store.run({ action: "navigate", sessionId, to })}
    onPage={(operation, id) => void store.run({ action: "tab", sessionId, operation, ...(id ? { id } : {}) })}
    onDraw={() => void store.pause(sessionId)}
    onRestart={restart}
    onLogins={() => (dialog = {})}
    onClose={() => void store.run({ action: "close", sessionId })}
  />

  <div class="body">
    {#if browser && open}
      {#key sessionId}
        <BrowserView bind:this={view} {store} state={browser} onBlocked={() => foot?.nudge()} onLeave={() => foot?.focusControl()} />
      {/key}
      <BrowserAsk {store} state={browser} />
    {:else}
      <BrowserStart state={browser} profiles={store.profiles} onOpen={openBrowser} />
    {/if}

    {#if store.offerImport && sources.length && !browser?.handoff}
      <section class="offer" aria-label={t("Bring your logins")}>
        <h3>{t("Bring your logins")}</h3>
        <p>{t("The agent can use sites where you are already signed in. You choose which.")}</p>
        <BrowserSources {sources} onPick={(source) => (dialog = { source })} />
        <button class="st-btn st-btn--quiet st-btn--sm later" type="button" onclick={() => store.declineImport()}>
          {t("Not now")}
        </button>
      </section>
    {/if}
  </div>

  {#if browser && open}
    {#if drawing}
      <DrawFoot {drawing} onContinue={finish} onDiscard={discard} />
    {:else}
      <BrowserFoot bind:this={foot} {store} state={browser} />
    {/if}
  {/if}
</div>

{#if dialog}
  <BrowserLogins {store} initial={dialog.source} onClose={() => (dialog = null)} />
{/if}

<style>
  /* The pane never scrolls as a whole, so it keeps no room for a scrollbar. */
  :global(#pane-browser) {
    scrollbar-gutter: auto;
  }

  .browser {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-width: 0;
    min-height: 0;
    background: var(--panel);
  }

  .body {
    position: relative;
    display: flex;
    flex: 1;
    flex-direction: column;
    min-height: 0;
  }

  .offer {
    position: absolute;
    right: 12px;
    bottom: 12px;
    z-index: 2;
    display: flex;
    flex-direction: column;
    gap: 8px;
    width: min(320px, calc(100% - 24px));
    max-height: calc(100% - 24px);
    padding: 14px;
    overflow-y: auto;
    border-radius: calc(12px * var(--round));
    background: var(--raised);
    box-shadow:
      inset 0 0 0 1px var(--line-strong),
      0 16px 40px rgba(0, 0, 0, 0.35);
  }

  .offer h3 {
    color: var(--text);
    font-size: 14px;
    font-weight: 600;
  }

  .offer p {
    color: var(--text-2);
    font-size: 12.5px;
    line-height: 1.5;
  }

  .later {
    align-self: flex-start;
  }
</style>
