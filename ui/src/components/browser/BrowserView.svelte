<script lang="ts">
  import { untrack } from "svelte";
  import type { BrowserInput, BrowserState } from "../../../../shared/browser";
  import { fitPage, keyInput, pagePoint, textParts } from "../../lib/browser/input";
  import type { BrowserFrame, BrowserStore } from "../../lib/browser/store.svelte";
  import { t } from "../../lib/i18n.svelte";
  import { macPlatform } from "../../lib/platform";
  import DrawBoard from "./DrawBoard.svelte";
  import FileChoice from "./FileChoice.svelte";

  interface Props {
    store: BrowserStore;
    state: BrowserState;
    /** A click on the page while the agent drives it. */
    onBlocked: () => void;
    /** Escape twice left the page. */
    onLeave: () => void;
  }

  let { store, state: browser, onBlocked, onLeave }: Props = $props();

  const INTERVAL = 33;
  const BUTTONS = ["left", "middle", "right"] as const;

  let stage: HTMLDivElement;
  let canvas: HTMLCanvasElement;
  let keys: HTMLTextAreaElement;
  let stageSize = $state({ width: 0, height: 0 });
  let pointer = $state<{ x: number; y: number } | null>(null);
  let clicks = $state(0);
  let escapedAt = 0;

  const sessionId = $derived(browser.sessionId);
  const title = $derived(browser.pages.find((page) => page.active)?.title || t("Browser page"));
  const sheet = $derived(fitPage(stageSize, browser.viewport));
  const drawing = $derived(store.drawings[sessionId]);
  const step = $derived(browser.step);
  /** The person drives: pointer and keys reach the page only then. */
  const mine = $derived(browser.control === "person");
  // A new click at a new place pulses once; other state changes leave it alone.
  const press = $derived(
    step && (step.do === "click" || step.do === "point") ? `${step.do}:${step.x}:${step.y}` : "",
  );

  $effect(() => {
    if (step?.x !== undefined && step.y !== undefined) pointer = { x: step.x, y: step.y };
  });
  $effect(() => {
    if (press) untrack(() => (clicks += 1));
  });
  $effect(() => {
    if (mine) return;
    released?.();
    moved = null;
    wheeled = null;
    keys.blur();
  });

  export function focusPage(): void {
    keys.focus({ preventScroll: true });
  }

  function paint(id: string): () => void {
    let next: BrowserFrame | null = null;
    let busy = false;
    let done = false;
    async function draw(): Promise<void> {
      if (busy) return;
      busy = true;
      // Only the newest picture is decoded; the ones that arrived meanwhile are dropped.
      while (next && !done) {
        const bytes = Uint8Array.from(atob(next.data), (char) => char.charCodeAt(0));
        next = null;
        try {
          const bitmap = await createImageBitmap(new Blob([bytes], { type: "image/jpeg" }));
          if (!done) {
            canvas.width = bitmap.width;
            canvas.height = bitmap.height;
            canvas.getContext("2d")?.drawImage(bitmap, 0, 0);
          }
          bitmap.close();
        } catch {
          // A broken picture is replaced by the next one.
        }
      }
      busy = false;
    }
    const off = store.subscribe(id, (frame) => {
      next = frame;
      void draw();
    });
    return () => {
      done = true;
      off();
    };
  }

  // The pane makes a new view for every chat, so nothing of another one stays.
  $effect(() => paint(sessionId));

  // The runtime sends pictures only while someone says they are looking.
  $effect(() => {
    const id = sessionId;
    let watching = false;
    let soon: ReturnType<typeof setTimeout> | undefined;
    const tell = (): void => {
      soon = undefined;
      const { clientWidth, clientHeight } = stage;
      const pixels = (size: number) =>
        Math.max(64, Math.min(4096, Math.round(size * window.devicePixelRatio)));
      if (clientWidth > 0 && !document.hidden) {
        watching = true;
        // The height too: the page takes the shape of the pane.
        const size = { width: pixels(clientWidth), height: pixels(clientHeight) };
        store.send({ action: "watch", sessionId: id, ...size });
      } else if (watching) {
        watching = false;
        store.send({ action: "unwatch", sessionId: id });
      }
    };
    const observer = new ResizeObserver(() => {
      stageSize = { width: stage.clientWidth, height: stage.clientHeight };
      // One message for a whole drag of the panel edge.
      soon ??= setTimeout(tell, 150);
    });
    observer.observe(stage);
    const timer = setInterval(tell, 10_000);
    document.addEventListener("visibilitychange", tell);
    return () => {
      observer.disconnect();
      clearInterval(timer);
      clearTimeout(soon);
      document.removeEventListener("visibilitychange", tell);
      if (watching) store.send({ action: "unwatch", sessionId: id });
    };
  });

  function input(value: BrowserInput): void {
    store.send({ action: "input", sessionId, input: value });
  }

  const at = (event: MouseEvent) => pagePoint(event, canvas.getBoundingClientRect(), browser.viewport);

  // Moves and wheel turns leave at most thirty times a second.
  let moved: { x: number; y: number } | null = null;
  let wheeled: { x: number; y: number; dx: number; dy: number } | null = null;
  let pending: ReturnType<typeof setTimeout> | undefined;
  let sentAt = 0;

  function flush(): void {
    clearTimeout(pending);
    pending = undefined;
    sentAt = performance.now();
    if (moved) input({ kind: "move", ...moved });
    if (wheeled) input({ kind: "wheel", ...wheeled });
    moved = null;
    wheeled = null;
  }

  function later(): void {
    const wait = INTERVAL - (performance.now() - sentAt);
    if (wait <= 0) flush();
    else pending ??= setTimeout(flush, wait);
  }

  function move(event: MouseEvent): void {
    if (!mine) return;
    moved = at(event);
    later();
  }

  function button(kind: "down" | "up", event: MouseEvent): void {
    flush();
    input({
      kind,
      ...at(event),
      button: BUTTONS[event.button] ?? "left",
      clicks: Math.max(1, Math.min(3, event.detail)),
    });
  }

  let released: (() => void) | undefined;

  function down(event: MouseEvent): void {
    if (event.button > 2) return;
    event.preventDefault();
    if (!mine) return onBlocked();
    keys.focus({ preventScroll: true });
    button("down", event);
    released?.();
    // A drag may end outside the picture.
    const up = (end: MouseEvent): void => {
      released?.();
      button("up", end);
    };
    const drag = (next: MouseEvent): void => {
      if (next.target !== canvas) move(next);
    };
    window.addEventListener("mouseup", up);
    window.addEventListener("mousemove", drag);
    released = () => {
      window.removeEventListener("mouseup", up);
      window.removeEventListener("mousemove", drag);
      released = undefined;
    };
  }

  $effect(() => {
    // Passive wheel listeners cannot keep the panel from scrolling.
    const wheel = (event: WheelEvent): void => {
      if (!mine) return;
      event.preventDefault();
      const unit = event.deltaMode === 1 ? 40 : event.deltaMode === 2 ? browser.viewport.height : 1;
      wheeled = {
        ...at(event),
        dx: (wheeled?.dx ?? 0) + event.deltaX * unit,
        dy: (wheeled?.dy ?? 0) + event.deltaY * unit,
      };
      later();
    };
    canvas.addEventListener("wheel", wheel, { passive: false });
    return () => {
      canvas.removeEventListener("wheel", wheel);
      clearTimeout(pending);
      released?.();
    };
  });

  function keydown(event: KeyboardEvent): void {
    if (!mine) return;
    // The page has the focus: the window's own shortcuts wait until it leaves.
    event.stopPropagation();
    if (event.isComposing || event.keyCode === 229) return;
    // Paste comes through its own event, with the text of this computer's clipboard.
    if ((event.ctrlKey || event.metaKey) && event.code === "KeyV") return;
    if (event.key === "Escape") {
      const now = performance.now();
      if (now - escapedAt < 600) {
        event.preventDefault();
        keys.blur();
        onLeave();
        return;
      }
      escapedAt = now;
    }
    // The page has a clipboard of its own, so the selected text is brought to this computer's.
    const copying = (macPlatform ? event.metaKey : event.ctrlKey) && !event.altKey && !event.shiftKey;
    if (copying && (event.code === "KeyC" || event.code === "KeyX")) {
      event.preventDefault();
      void store.copy(sessionId, event.code === "KeyX" ? "cut" : "copy");
      return;
    }
    const value = keyInput(event);
    if (!value) return;
    event.preventDefault();
    input(value);
  }

  function type(text: string): void {
    void store.type(sessionId, textParts(text));
  }
</script>

<div class="stage" bind:this={stage}>
  <FileChoice {store} state={browser} />
  <div class="sheet" class:is-agent={browser.control === "agent"} style:width={`${sheet.width}px`} style:height={`${sheet.height}px`}>
    <!-- svelte-ignore a11y_no_interactive_element_to_noninteractive_role (a picture of the page that takes the pointer) -->
    <canvas
      bind:this={canvas}
      role="img"
      aria-label={title}
      onmousedown={down}
      onmousemove={move}
      oncontextmenu={(event) => event.preventDefault()}
    ></canvas>
    <textarea
      bind:this={keys}
      class="keys"
      tabindex={mine ? 0 : -1}
      disabled={!mine}
      autocomplete="off"
      spellcheck="false"
      aria-label={t("Browser page")}
      aria-describedby="browser-leave"
      onkeydown={keydown}
      onpaste={(event) => {
        event.preventDefault();
        type(event.clipboardData?.getData("text/plain") ?? "");
      }}
      oncompositionend={(event) => {
        type(event.data);
        event.currentTarget.value = "";
      }}
    ></textarea>
    <span class="sr-only" id="browser-leave">{t("Press Escape twice to leave the page.")}</span>
    {#if drawing}
      <DrawBoard {drawing} viewport={browser.viewport} width={sheet.width} />
    {/if}
    {#if pointer && browser.control === "agent"}
      <div
        class="cursor"
        class:is-idle={!step}
        aria-hidden="true"
        style:translate={`${(pointer.x / browser.viewport.width) * sheet.width}px ${(pointer.y / browser.viewport.height) * sheet.height}px`}
      >
        {#if press}{#key clicks}<span class="pulse"></span>{/key}{/if}
        <svg width="16" height="16" viewBox="0 0 16 16">
          <path d="M1.5 1.5 14 6.4 8.3 8.3 6.4 14Z" />
        </svg>
      </div>
    {/if}
  </div>
</div>

<style>
  .stage {
    position: relative;
    display: flex;
    flex: 1;
    /* The page starts at the top, as in any browser. */
    align-items: flex-start;
    justify-content: center;
    min-width: 0;
    min-height: 0;
  }

  /* Out of the flow, so the picture never decides how large the stage is. */
  .sheet {
    position: absolute;
    outline: 1px solid var(--line-strong);
    /* The page reaches the edges of the pane, so the outline is drawn on it. */
    outline-offset: -1px;
  }

  .sheet.is-agent {
    outline-color: var(--primary);
  }

  .sheet:focus-within {
    outline: 2px solid var(--muted);
    outline-offset: -2px;
  }

  canvas {
    display: block;
    width: 100%;
    height: 100%;
    background: var(--surface);
    cursor: default;
  }

  .keys {
    position: absolute;
    top: 0;
    left: 0;
    width: 1px;
    height: 1px;
    padding: 0;
    border: 0;
    opacity: 0;
    pointer-events: none;
    resize: none;
  }

  .cursor {
    position: absolute;
    top: 0;
    left: 0;
    pointer-events: none;
    transition:
      translate 180ms var(--ease),
      opacity 180ms var(--ease);
  }

  .cursor.is-idle {
    opacity: 0;
  }

  .cursor svg {
    display: block;
    /* The tip of the arrow sits on the point. */
    margin: -1.5px 0 0 -1.5px;
    fill: var(--primary);
    stroke: var(--on-primary);
    stroke-width: 1;
    stroke-linejoin: round;
  }

  .pulse {
    position: absolute;
    top: -12px;
    left: -12px;
    width: 24px;
    height: 24px;
    border: 2px solid var(--primary);
    border-radius: 50%;
    opacity: 0;
    animation: pulse 420ms var(--ease) 180ms;
  }

  @keyframes pulse {
    from {
      opacity: 1;
      scale: 0.25;
    }
    to {
      opacity: 0;
      scale: 1;
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .cursor {
      transition: none;
    }

    .pulse {
      animation: none;
    }
  }
</style>
