<script lang="ts">
  import { SummaryInteractionPacketSchema, type SummaryInteraction } from "../../../shared/summary-interaction";
  import { appearance } from "../lib/appearance.svelte";
  import { t } from "../lib/i18n.svelte";
  import { themeState } from "../lib/theme.svelte";
  import manropeCyrillic from "../assets/fonts/manrope-cyrillic.woff2?url";
  import manropeLatin from "../assets/fonts/manrope-latin.woff2?url";
  import interCyrillic from "@fontsource-variable/inter/files/inter-cyrillic-wght-normal.woff2?url";
  import interLatin from "@fontsource-variable/inter/files/inter-latin-wght-normal.woff2?url";
  import { parseSummaryMessage, SUMMARY_SANDBOX } from "../lib/markdown/sanitize";
  import type { SummaryActionMessage } from "../lib/markdown/sanitize";
  import { SummaryHtmlStream, type SummaryToken } from "../lib/markdown/summary-tokenizer";
  import { ACCENT_ROLES_CSS, summaryKitCss } from "../lib/markdown/summary-kit";
  import { themeCss } from "../lib/markdown/theme";
  import { fallbackToken, HARNESS_TOKENS } from "../lib/markdown/tokens";

  interface Props {
    html: string;
    complete?: boolean;
    variant?: "summary" | "status";
    hasLead?: boolean;
    title?: string;
    searchQuery?: string;
    searchMatchCase?: boolean;
    searchActiveOccurrence?: number;
    onFindRect?: ((rect: { top: number; bottom: number }) => void) | undefined;
    onAction?: (message: SummaryActionMessage) => void;
    onInteraction?: ((message: SummaryInteraction) => void) | undefined;
  }

  let {
    html,
    complete = false,
    variant = "summary",
    hasLead = false,
    title = t("Summary"),
    searchQuery = "",
    searchMatchCase = false,
    searchActiveOccurrence = -1,
    onFindRect,
    onAction,
    onInteraction,
  }: Props = $props();

  const TYPE = "flecten-summary";
  const VERSION = 1;
  // ponytail: hard cap per artifact. Stream larger reports from disk if they ever need it.
  const MAX_SUMMARY_CHARS = 512 * 1024;
  const CYRILLIC_RANGE =
    "U+0301, U+0400-045F, U+0490-0491, U+04B0-04B1, U+2116";
  const LATIN_RANGE =
    "U+0000-00FF, U+0131, U+0152-0153, U+02BB-02BC, U+02C6, U+02DA, U+02DC, U+0304, U+0308, U+0329, U+2000-206F, U+20AC, U+2122, U+2191, U+2193, U+2212, U+2215, U+FEFF, U+FFFD";

  // Accent tokens reach the frame under internal names; ACCENT_ROLES_CSS gives them back
  // to var(--primary) only where accent is allowed.
  const ACCENT: Record<string, string> = {
    "--primary": "--summary-accent",
    "--primary-end": "--summary-accent-end",
    "--primary-hover": "--summary-accent-hover",
  };

  function tokensCss(): string {
    const style =
      typeof document === "undefined" ? null : getComputedStyle(document.documentElement);
    const entries = Object.keys(HARNESS_TOKENS).map((name) => {
      const value = style?.getPropertyValue(name).trim() || fallbackToken(name);
      const accent = ACCENT[name];
      return accent ? `${accent}:${value};${name}:var(--text-2)` : `${name}:${value}`;
    });
    return `:root{${entries.join(";")}}${ACCENT_ROLES_CSS}`;
  }

  function base64(data: ArrayBuffer): string {
    const bytes = new Uint8Array(data);
    let binary = "";
    for (let index = 0; index < bytes.length; index += 0x8000) {
      binary += String.fromCharCode(...bytes.subarray(index, index + 0x8000));
    }
    return btoa(binary);
  }

  async function fontFace(family: string, weight: string, url: string, range: string): Promise<string> {
    try {
      const response = await fetch(url);
      if (!response.ok) return "";
      const data = await response.arrayBuffer();
      return `@font-face{font-family:"${family}";src:url(data:font/woff2;base64,${base64(data)}) format("woff2");font-weight:${weight};font-style:normal;font-display:block;unicode-range:${range}}`;
    } catch {
      return "";
    }
  }

  // The summary frame cannot reach the app's font files, so the active theme's typeface is inlined.
  const faces = new Map<"Inter Variable" | "Manrope", Promise<string>>();
  function fontCss(): Promise<string> {
    const family = themeState.current === "minimalism" ? "Inter Variable" : "Manrope";
    let css = faces.get(family);
    if (!css) {
      const parts =
        family === "Inter Variable"
          ? [fontFace(family, "100 900", interCyrillic, CYRILLIC_RANGE), fontFace(family, "100 900", interLatin, LATIN_RANGE)]
          : [fontFace(family, "200 800", manropeCyrillic, CYRILLIC_RANGE), fontFace(family, "200 800", manropeLatin, LATIN_RANGE)];
      css = Promise.all(parts).then((loaded) => loaded.join(""));
      faces.set(family, css);
    }
    return css;
  }

  // ponytail: cache the config for this artifact; hoist the cache to the module if
  // many summaries on screen make the repeated font encoding visible.
  let config: Promise<string> | null = null;

  function configCss(): Promise<string> {
    config ??= fontCss().then(
      (font) =>
        `${font}${themeCss}${summaryKitCss}${tokensCss()}html,body{margin:0;max-width:100%;background:transparent}body{color:var(--text-body);font-family:var(--font);-webkit-font-smoothing:antialiased}#summary-root{max-width:100%;padding:0;zoom:var(--summary-scale,1)}`,
    );
    return config;
  }

  const summaryUrl = "flecten-summary://shell";

  let frame = $state<HTMLIFrameElement | null>(null);
  let height = $state(0);
  let streaming = $state(false);
  const visible = $derived(streaming && height > 0);
  const isStatus = $derived(variant === "status");

  let scanner = new SummaryHtmlStream();
  let sourceText = "";
  let pending: SummaryToken[] = [];
  let frameReady = false;
  let configuring = false;
  let finished = false;
  let sentFinish = false;
  let generation = 0;
  let raf = 0;
  let flushTimer: ReturnType<typeof setTimeout> | undefined;
  let shrinkTimer: ReturnType<typeof setTimeout> | undefined;

  function post(message: Record<string, unknown>): void {
    frame?.contentWindow?.postMessage({ type: TYPE, version: VERSION, ...message }, "*");
  }

  function applyHeight(next: number): void {
    const value = Math.max(0, Math.min(20000, Math.ceil(next)));
    if (value >= height) {
      clearTimeout(shrinkTimer);
      height = value;
      return;
    }
    clearTimeout(shrinkTimer);
    shrinkTimer = setTimeout(() => {
      height = value;
    }, 140);
  }

  function resetStream(): void {
    generation += 1;
    scanner = new SummaryHtmlStream();
    sourceText = "";
    pending = [];
    finished = false;
    sentFinish = false;
    streaming = false;
    height = 0;
    clearTimeout(shrinkTimer);
    if (frameReady) post({ kind: "reset" });
  }

  function flush(): void {
    if (!frameReady) return;
    const target = frame?.contentWindow;
    if (!target) return;
    if (pending.length > 0) {
      target.postMessage({ type: TYPE, version: VERSION, kind: "append", tokens: pending }, "*");
      pending = [];
    }
    if (finished && !sentFinish) {
      target.postMessage({ type: TYPE, version: VERSION, kind: "finish", generation }, "*");
      sentFinish = true;
    }
  }

  function schedule(): void {
    if (raf !== 0 || flushTimer !== undefined) return;
    const run = () => {
      if (raf !== 0) {
        cancelAnimationFrame(raf);
        raf = 0;
      }
      if (flushTimer !== undefined) {
        clearTimeout(flushTimer);
        flushTimer = undefined;
      }
      flush();
    };
    raf = requestAnimationFrame(run);
    flushTimer = setTimeout(run, 16);
  }

  $effect(() => {
    const source = html.slice(0, MAX_SUMMARY_CHARS);
    const done = complete;
    if (!source.startsWith(sourceText) || (finished && source !== sourceText)) resetStream();
    if (source.length > sourceText.length) {
      const chunk = source.slice(sourceText.length);
      sourceText = source;
      for (const token of scanner.push(chunk)) pending.push(token);
    }
    if (done && !finished) {
      for (const token of scanner.finish()) pending.push(token);
      finished = true;
    }
    schedule();
  });

  $effect(() => {
    const element = frame;
    if (!element) return;
    let disposed = false;
    let interactionPort: MessagePort | undefined;
    const receive = (event: MessageEvent) => {
      if (event.source !== element.contentWindow) return;
      const message = parseSummaryMessage(event.data);
      if (!message) return;
      if (message.kind === "ready") {
        if (frameReady || configuring) return;
        const target = element.contentWindow;
        if (!target) return;
        configuring = true;
        void configCss()
          .then((css) => {
            if (disposed) return;
            const channel = new MessageChannel();
            interactionPort = channel.port1;
            channel.port1.onmessage = ({ data }: MessageEvent<unknown>) => {
              if (disposed) return;
              if (
                data &&
                typeof data === "object" &&
                (data as Record<string, unknown>).kind === "action"
              ) {
                const record = data as Record<string, unknown>;
                const parsed = parseSummaryMessage({
                  type: TYPE,
                  version: VERSION,
                  kind: "action",
                  action: record.action,
                  payload: record.payload,
                });
                if (parsed && parsed.kind === "action") onAction?.(parsed);
                return;
              }
              if (!sentFinish || !onInteraction) return;
              const packet = SummaryInteractionPacketSchema.safeParse(data);
              if (packet.success && packet.data.generation === generation) {
                onInteraction(packet.data.interaction);
              }
            };
            target.postMessage(
              {
                type: TYPE,
                version: VERSION,
                kind: "config",
                css,
                variant,
                scale: appearance.summaryScale / 100,
                textScale: appearance.textScale / 100,
                codeFontSize: appearance.codeFontSize,
              },
              "*",
              [channel.port2],
            );
            frameReady = true;
            schedule();
          })
          .finally(() => {
            configuring = false;
          });
        return;
      }
      if (message.kind === "content") {
        streaming = true;
        return;
      }
      if (message.kind === "height") {
        applyHeight(message.height);
        return;
      }
      if (message.kind === "find-rect") {
        const frameRect = element.getBoundingClientRect();
        onFindRect?.({
          top: frameRect.top + message.top,
          bottom: frameRect.top + message.bottom,
        });
        return;
      }
      // Actions are accepted exclusively over the gesture-gated MessageChannel port.
    };
    window.addEventListener("message", receive);
    return () => {
      disposed = true;
      interactionPort?.close();
      window.removeEventListener("message", receive);
    };
  });

  $effect(() => {
    const scale = appearance.summaryScale / 100;
    const textScale = appearance.textScale / 100;
    const codeFontSize = appearance.codeFontSize;
    const currentVariant = variant;
    if (!frameReady) return;
    post({ kind: "scale", scale, textScale, codeFontSize, variant: currentVariant });
  });

  $effect(() => {
    const activeTheme = themeState.current;
    void activeTheme;
    config = null;
    if (!frameReady) return;
    void configCss().then((css) => {
      if (frameReady) post({ kind: "theme", css });
    });
  });

  $effect(() => {
    const query = searchQuery;
    const matchCase = searchMatchCase;
    const activeOccurrence = searchActiveOccurrence;
    void height;
    if (!frameReady) return;
    post({ kind: "find", query, matchCase, activeOccurrence });
  });

  $effect(() => {
    return () => {
      if (raf !== 0) cancelAnimationFrame(raf);
      clearTimeout(flushTimer);
      clearTimeout(shrinkTimer);
    };
  });
</script>

<div
  class="summary-shell"
  class:is-status={isStatus}
  class:has-lead={hasLead}
  class:is-loading={!visible}
  class:is-visible={visible}
  aria-busy={!visible}
>
  {#if !visible}
    <div class="summary-skeleton" role="status" aria-label={t("Preparing summary")}>
      {#if isStatus}
        <span class="line" style="width: 58%"></span>
        <span class="line" style="width: 36%"></span>
      {:else}
        <span class="line is-title" style="width: 34%"></span>
        <span class="line" style="width: 88%"></span>
        <span class="line" style="width: 72%"></span>
      {/if}
    </div>
  {/if}
  <iframe
    bind:this={frame}
    class="summary summary-frame"
    {title}
    src={summaryUrl}
    sandbox={SUMMARY_SANDBOX}
    referrerpolicy="no-referrer"
    scrolling="no"
    style:height={`${height}px`}
  ></iframe>
</div>

<style>
  .summary-shell {
    position: relative;
    margin-top: 0;
    padding: 0;
    border-radius: 0;
    background: transparent;
    box-shadow: none;
  }

  .summary-shell.has-lead {
    margin-top: 10px;
  }

  .summary-shell.is-loading {
    min-height: 64px;
  }

  .summary-shell.is-status.is-loading {
    min-height: 28px;
  }

  .summary-frame {
    display: block;
    width: 100%;
    border: 0;
    background: transparent;
    color-scheme: dark;
    opacity: 0;
    pointer-events: none;
    transition: opacity 200ms var(--ease);
  }

  .summary-shell.is-visible .summary-frame {
    opacity: 1;
    pointer-events: auto;
  }

  .summary-skeleton {
    position: absolute;
    inset: 2px 0 0;
    display: flex;
    flex-direction: column;
    gap: 8px;
    pointer-events: none;
  }

  .summary-skeleton .line {
    display: block;
    height: 10px;
    border-radius: 5px;
    background: linear-gradient(
      90deg,
      var(--raised) 0%,
      var(--line-strong) 48%,
      var(--raised) 100%
    );
    background-size: 220% 100%;
    animation: summary-shimmer 1.5s linear infinite;
  }

  .summary-skeleton .line.is-title {
    height: 13px;
    margin-bottom: 1px;
  }

  @keyframes summary-shimmer {
    from {
      background-position: 120% 0;
    }
    to {
      background-position: -120% 0;
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .summary-frame {
      transition: none;
    }

    .summary-skeleton .line {
      animation: none;
    }
  }
</style>
