<script lang="ts">
  import type { ComponentProps } from "svelte";
  import { McpAppSchema, McpResultDataSchema, type McpApp } from "../../../../shared/mcp";
  import { requestAgent } from "../../lib/desktop";
  import { embeddedFontCss } from "../../lib/embedded-fonts";
  import { t } from "../../lib/i18n.svelte";
  import { appFrameUrl } from "../../lib/mcp/app-frame";
  import { type Ask, askQueue, type DisplayMode } from "../../lib/mcp/app-host";
  import { mcpCall, widgetUri } from "../../lib/mcp/app-names";
  import { kept, rememberHeight, toolHeight } from "../../lib/mcp/app-store.svelte";
  import { hostContext, hostStyles, watchTheme } from "../../lib/mcp/app-theme";
  import { windowHost } from "../../lib/mcp/app-window";
  import { readResult, structuredView } from "../../lib/mcp/app-values";
  import { toolArgs } from "../../lib/tool-presentation";
  import type { RunAction } from "../../lib/types";
  import Icon from "../Icon.svelte";
  import Markdown from "../Markdown.svelte";
  import McpFrame from "./McpFrame.svelte";
    import McpStructured from "./McpStructured.svelte";
  import McpWidgetBar from "./McpWidgetBar.svelte";
  import ServerLogo from "./ServerLogo.svelte";
  import "./mcp-widget.css";

  let { action, sessionId }: { action: RunAction; sessionId: string } = $props();

  const INLINE_MAX = 640;
  /** For a widget that has no height of its own and fills what it is given, such as a map. */
  const FILLING = 440;
  const data = $derived(McpResultDataSchema.safeParse(action.detail?.resultData).data);
  const call = $derived(mcpCall(action.tool ?? "", action.detail?.resultData));
  const server = $derived(call?.server ?? "");
  const serverName = $derived(call?.serverName ?? "");
  const tool = $derived(call?.tool ?? "");
  const title = $derived(call?.title ?? tool);
  const uri = $derived(widgetUri(action));

  let near = $state(false);
  let app = $state.raw<McpApp | undefined>();
  let src = $state("");
  let attempt = $state(0);
  let failed = $state(false);
  let ready = $state(false);
  /** Height the widget asked for; 0 until it has. */
  let wanted = $state(0);
  let late = $state(false);
  let mode = $state<DisplayMode>("inline");
  let width = $state(0);
  let fullHeight = $state(0);
  let fonts = "";
  let styles = $state.raw(hostStyles());
  let ask = $state.raw<Ask | undefined>();
  let root: HTMLElement;
  let layer: HTMLElement;
  let frame = $state<McpFrame>();
  let closeButton = $state<HTMLButtonElement>();
  let opener: HTMLElement | null = null;
  let touched = Number.NEGATIVE_INFINITY;
  let opening = 0;
  let shrink: ReturnType<typeof setTimeout> | undefined;
  let queue = askQueue((next) => (ask = next));

  const remembered = $derived(kept(action.id).height ?? toolHeight(server, tool) ?? 160);
  const height = $derived(wanted ? Math.min(wanted, INLINE_MAX) : remembered);
  const overflowing = $derived(wanted > INLINE_MAX);
  const settled = $derived(!action.running && ["succeeded", "failed", "cancelled", "interrupted"].includes(action.state ?? ""));
  const outcome = $derived.by(() => {
    if (!settled) return undefined;
    if (data?.app?.result) return { result: data.app.result };
    if (action.state !== "succeeded") return { cancelled: action.detail?.error || (action.state ?? "cancelled") };
    const text = action.detail?.output;
    return {
      result: {
        content: text ? [{ type: "text" as const, text }] : [],
        ...(data?.structuredContent ? { structuredContent: data.structuredContent as Record<string, unknown> } : {}),
      },
    };
  });
  const fallback = $derived(readResult(action.detail?.output ?? "", data?.structuredContent));
  const fallbackView = $derived(failed ? structuredView(fallback.data) : undefined);

  const host = windowHost({
    server: () => server,
    serverName: () => serverName,
    sessionId: () => sessionId,
    callId: () => action.id,
    ask: (next) => queue.ask(next),
    display(next) {
      if (next === "inline") collapse();
      // Only right after the person used this widget, so nothing covers the window on its own.
      else if (next === "fullscreen" && (performance.now() - touched < 5000 || document.activeElement === layer.querySelector("iframe")))
        expand();
      return mode;
    },
  });

  function context() {
    return hostContext({
      styles,
      fonts,
      mode,
      size: mode === "fullscreen" ? { width, height: fullHeight } : { width, maxHeight: INLINE_MAX },
      tool: { name: tool, title },
      viewState: kept(action.id).state ?? null,
    });
  }

  async function open(address: string): Promise<void> {
    const ticket = ++opening;
    try {
      const response = await requestAgent({ type: "mcp.app.open", server, uri: address });
      const next = McpAppSchema.parse(response.mcpApp);
      fonts = await embeddedFontCss();
      const url = await appFrameUrl(server, next);
      if (ticket !== opening) return;
      kept(action.id).uri = address;
      queue = askQueue((item) => (ask = item));
      src = url;
      app = next;
    } catch {
      if (ticket === opening) failed = true;
    }
  }

  function close(): void {
    opening += 1;
    queue.close();
    collapse();
    app = undefined;
    ready = false;
    late = false;
  }

  function reload(): void {
    close();
    failed = false;
    wanted = 0;
    attempt += 1;
    if (uri && server) void open(uri);
  }

  function size(next: number): void {
    let value = Math.max(1, Math.min(20_000, Math.ceil(next)));
    // The first answer equal to the height it was given means "as high as you let me"; a real height comes again.
    if (!wanted && value === Math.round(height) && value < FILLING) value = FILLING;
    clearTimeout(shrink);
    const apply = () => {
      wanted = value;
      if (mode === "inline") rememberHeight(action.id, server, tool, Math.min(value, INLINE_MAX));
    };
    if (value >= wanted) apply();
    else shrink = setTimeout(apply, 140);
  }

  function expand(): void {
    if (mode === "fullscreen" || !app) return;
    opener = document.activeElement as HTMLElement | null;
    // The place in the chat keeps its height, so the thread does not move underneath.
    root.style.minHeight = `${root.offsetHeight}px`;
    mode = "fullscreen";
    // The top layer covers the window without moving the frame: moving it would load it again.
    layer.popover = "manual";
    layer.showPopover();
    queueMicrotask(() => closeButton?.focus());
  }

  function collapse(): void {
    if (mode !== "fullscreen") return;
    mode = "inline";
    layer.hidePopover();
    layer.removeAttribute("popover");
    root.style.minHeight = "";
    opener?.focus({ preventScroll: true });
  }

  function onKeydown(event: KeyboardEvent): void {
    if (mode !== "fullscreen" || event.key !== "Escape") return;
    event.preventDefault();
    event.stopPropagation();
    collapse();
  }

  function scrollRoot(node: HTMLElement): HTMLElement | null {
    for (let element = node.parentElement; element; element = element.parentElement) {
      const overflow = getComputedStyle(element).overflowY;
      if (overflow === "auto" || overflow === "scroll") return element;
    }
    return null;
  }

  // Mounted only near the viewport. The margin is narrower than the rows the thread keeps,
  // so a widget is put away before its row is removed.
  function watch(node: HTMLElement) {
    const observer = new IntersectionObserver(([entry]) => (near = entry?.isIntersecting === true), {
      root: scrollRoot(node),
      rootMargin: "60% 0px",
    });
    observer.observe(node);
    const stopTheme = watchTheme(() => (styles = hostStyles()));
    return {
      destroy() {
        observer.disconnect();
        stopTheme();
        clearTimeout(shrink);
        opening += 1;
        queue.close();
      },
    };
  }

  $effect(() => {
    const address = uri;
    if (near && address && server && !app && !failed) void open(address);
  });

  $effect(() => {
    if (near || !app || mode === "fullscreen") return;
    void frame?.teardown().then(() => {
      if (!near) close();
    });
  });

  // A widget that never reports a size is still shown.
  $effect(() => {
    if (!ready || wanted) return;
    const timer = setTimeout(() => (late = true), 600);
    return () => clearTimeout(timer);
  });
</script>

<svelte:window onkeydowncapture={onKeydown} />

<div class="mcp-widget" bind:this={root} use:watch data-call={action.id}>
  <div
    class="mcp-layer"
    class:is-full={mode === "fullscreen"}
    class:has-border={app?.prefersBorder === true}
    bind:this={layer}
    role={mode === "fullscreen" ? "dialog" : "group"}
    aria-label={t("Widget from {0}: {1}", [serverName, title])}
  >
    <header onpointerdown={() => (touched = performance.now())}>
      <ServerLogo id={server} address={call?.address} src={call?.icon} />
      <span class="server">{serverName}</span>
      <span class="title">{title}</span>
      {#if mode === "fullscreen"}
        <button class="act is-shown" type="button" bind:this={closeButton} onclick={collapse}>
          <Icon name="shrink" size={13} />{t("Close")}
        </button>
      {:else if app && !failed}
        <button class="act" class:is-shown={overflowing} type="button" onclick={expand}>
          <Icon name="expand" size={13} />{t("Expand")}
        </button>
        <button class="act" type="button" onclick={reload}><Icon name="refresh" size={13} />{t("Reload")}</button>
      {/if}
    </header>
    {#if app?.saved}<p class="note">{t("Saved copy, the service is not connected")}</p>{/if}
    {#if data?.app && !data.app.result && action.state === "succeeded"}
      <p class="note">{t("The result is too large for the widget, so it got only the text")}</p>
    {/if}
    {#if failed}
      <div class="failed">
        <p role="status">{t("The widget did not open")}</p>
        <button class="st-btn st-btn--sm" type="button" onclick={reload}>{t("Reload")}</button>
      </div>
      {#if fallback.text}<div class="fallback"><Markdown text={fallback.text} /></div>{/if}
      {#if fallbackView}<McpStructured view={fallbackView} />{/if}
    {:else}
      <div class="box" style:height={mode === "inline" ? `${height}px` : undefined} bind:clientWidth={width} bind:clientHeight={fullHeight}>
        {#if app}
          {@const result = outcome as ComponentProps<typeof McpFrame>["outcome"]}
          <div class="frame" class:is-hidden={!(ready && (wanted || late))}>
            {#key attempt}
              <McpFrame
                bind:this={frame}
                {src}
                {app}
                {host}
                {context}
                title={t("Widget from {0}: {1}", [serverName, title])}
                args={toolArgs(action.detail?.input)}
                outcome={result}
                onReady={() => (ready = true)}
                onSize={size}
                onFail={() => {
                  close();
                  failed = true;
                }}
              />
            {/key}
          </div>
        {/if}
        {#if !(ready && (wanted || late))}<div class="skeleton" aria-hidden="true"></div>{/if}
      </div>
      {#if ask}
        <div onpointerdown={() => (touched = performance.now())} role="presentation">
          <McpWidgetBar {ask} {serverName} onAnswer={(answer) => queue.answer(answer)} />
        </div>
      {/if}
    {/if}
  </div>
</div>
