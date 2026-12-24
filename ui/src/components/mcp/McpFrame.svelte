<script lang="ts">
  import type { AppBridge } from "@modelcontextprotocol/ext-apps/app-bridge";
  import type { McpApp } from "../../../../shared/mcp";
  import { APP_VERSION } from "../../lib/app-version";
  import { frameHandshake } from "../../lib/mcp/app-frame";
  import { connectWidget, type WidgetHost } from "../../lib/mcp/app-host";
  import { browser } from "../../lib/remote/state.svelte";

  type Context = Parameters<AppBridge["setHostContext"]>[0];
  type Result = Parameters<AppBridge["sendToolResult"]>[0];

  interface Props {
    src: string;
    app: McpApp;
    title: string;
    host: WidgetHost;
    context: () => Context;
    args: Record<string, unknown>;
    /** Absent while the call still runs. */
    outcome: { result: Result } | { cancelled: string } | undefined;
    onReady: () => void;
    onSize: (height: number) => void;
    onFail: () => void;
  }
  let { src, app, title, host, context, args, outcome, onReady, onSize, onFail }: Props = $props();

  const START_MS = 15_000;
  let frame: HTMLIFrameElement;
  let bridge: AppBridge | undefined;
  let ready = $state(false);
  let inputSent = false;
  let resultSent = false;
  let gone = false;
  let timer: ReturnType<typeof setTimeout> | undefined;

  function fail(): void {
    if (gone) return;
    stop();
    onFail();
  }

  function stop(): void {
    gone = true;
    clearTimeout(timer);
    void bridge?.close();
    bridge = undefined;
  }

  /** The widget gets a moment to save before its frame is removed. */
  export async function teardown(): Promise<void> {
    if (ready) await bridge?.teardownResource({}, { timeout: 500 }).catch(() => undefined);
  }

  async function start(): Promise<void> {
    const target = frame.contentWindow;
    if (!target) return fail();
    try {
      const next = await connectWidget(target, host, { version: APP_VERSION, context: context(), meta: app });
      if (gone) return void next.close();
      bridge = next;
      next.oninitialized = () => {
        clearTimeout(timer);
        ready = true;
        onReady();
      };
      next.onsizechange = ({ height }) => {
        if (height !== undefined) onSize(height);
      };
      target.postMessage({ type: "flecten.mcp-app.html", html: app.html }, "*");
    } catch {
      fail();
    }
  }

  // Sandbox and permissions are set before the address, or the first load would run without them.
  function load(node: HTMLIFrameElement) {
    // In the browser the frame would share the origin of the app, so it gets none.
    node.setAttribute("sandbox", browser ? "allow-scripts allow-forms" : "allow-scripts allow-same-origin allow-forms");
    // Camera, microphone and location are never offered to a widget.
    if (app.permissions?.clipboardWrite) node.setAttribute("allow", "clipboard-write");
    const handshake = frameHandshake({ send: () => void start(), left: fail });
    const receive = (event: MessageEvent) => {
      if (!gone && event.source === node.contentWindow) handshake(event.data);
    };
    addEventListener("message", receive);
    timer = setTimeout(fail, START_MS);
    node.src = src;
    return {
      destroy() {
        removeEventListener("message", receive);
        void teardown();
        stop();
      },
    };
  }

  $effect(() => {
    const next = context();
    if (ready) bridge?.setHostContext(next);
  });

  $effect(() => {
    const done = outcome;
    if (!ready || !bridge) return;
    if (!inputSent) {
      inputSent = true;
      void bridge.sendToolInput({ arguments: $state.snapshot(args) });
    }
    if (!done || resultSent) return;
    resultSent = true;
    if ("result" in done) void bridge.sendToolResult($state.snapshot(done.result) as Result);
    else void bridge.sendToolCancelled({ reason: done.cancelled });
  });
</script>

<iframe bind:this={frame} {title} referrerpolicy="no-referrer" use:load></iframe>

<style>
  iframe {
    display: block;
    width: 100%;
    height: 100%;
    border: 0;
    background: transparent;
    /* The same scheme as the document written into it, or the browser paints an opaque backdrop. */
    color-scheme: dark;
  }
</style>
