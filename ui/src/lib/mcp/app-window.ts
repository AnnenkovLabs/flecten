import { addComposerText, composerDrafts, composerTaskKey } from "../composer/drafts.svelte";
import { openExternal, requestAgent } from "../desktop";
import { extensions } from "../settings/extensions.svelte";
import { focusComposer } from "../ui-polish";
import type { Answer, Ask, DisplayMode, WidgetHost } from "./app-host";
import { grantFor, kept, setContextNote, widgetNotes } from "./app-store.svelte";

/** A widget's requests, carried out by this window for one call in one chat. */
export function windowHost(widget: {
  server(): string;
  serverName(): string;
  sessionId(): string;
  callId(): string;
  ask(ask: Ask): Promise<Answer>;
  display(mode: DisplayMode | "pip"): DisplayMode;
}): WidgetHost {
  return {
    server: () => extensions.mcp?.servers.find((entry) => entry.id === widget.server()),
    grant: () => grantFor(widget.sessionId(), widget.server()),
    ask: widget.ask,
    display: widget.display,
    // A call may run for a minute, past the usual wait of a window command.
    call: async (tool, args) =>
      (await requestAgent({ type: "mcp.app.call", server: widget.server(), tool, args }, 65_000))
        .mcpResult,
    read: async (uri) =>
      (await requestAgent({ type: "mcp.app.read", server: widget.server(), uri })).mcpResource,
    open: openExternal,
    draft(text) {
      addComposerText(text, composerTaskKey(widget.sessionId()));
      composerDrafts.insertion += 1;
      widgetNotes.added[widget.sessionId()] = widget.serverName();
      focusComposer();
    },
    async context(text) {
      const [sessionId, callId, server] = [widget.sessionId(), widget.callId(), widget.server()];
      await requestAgent({ type: "mcp.app.context", sessionId, callId, server, text });
      setContextNote(
        sessionId,
        text ? { callId, server, serverName: widget.serverName(), at: Date.now() } : { callId },
      );
    },
    save(name, data) {
      const url = URL.createObjectURL(data);
      const anchor = document.createElement("a");
      anchor.href = url;
      anchor.download = name;
      anchor.click();
      setTimeout(() => URL.revokeObjectURL(url), 1000);
    },
    keep(state) {
      kept(widget.callId()).state = state;
    },
  };
}
