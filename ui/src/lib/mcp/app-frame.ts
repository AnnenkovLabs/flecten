import type { McpAppMeta } from "../../../../shared/mcp";
import { protocolUrl } from "../remote/state.svelte";

/** Each server gets an origin of its own, so one widget cannot read the storage of another. */
export async function appFrameUrl(server: string, meta: Pick<McpAppMeta, "csp" | "permissions">) {
  // Plain HTTP on a LAN has no `crypto.subtle`. A browser gives widgets no origin of their own
  // (McpFrame drops `allow-same-origin`), so there the name only has to be well formed.
  const digest = crypto.subtle
    ? await crypto.subtle.digest("SHA-256", new TextEncoder().encode(server))
    : new ArrayBuffer(16);
  const host = Array.from(new Uint8Array(digest).slice(0, 16), (byte) =>
    byte.toString(16).padStart(2, "0"),
  ).join("");
  const bytes = new TextEncoder().encode(
    JSON.stringify({ csp: meta.csp, permissions: meta.permissions }),
  );
  const csp = btoa(String.fromCharCode(...bytes))
    .replaceAll("+", "-")
    .replaceAll("/", "_")
    .replaceAll("=", "");
  return protocolUrl("flecten-app", `${host}/?csp=${csp}`);
}

/**
 * The window side of `shell/mcp-app-protocol.mjs`. The HTML is handed over once: a frame that asks again
 * or leaves has navigated away, and `left` ends the widget. Returns true for a message of the frame itself.
 */
export function frameHandshake(options: { send: () => void; left: () => void }) {
  let sent = false;
  return (data: unknown): boolean => {
    const type = (data as { type?: unknown } | null)?.type;
    if (type === "flecten.mcp-app.ready" && !sent) {
      sent = true;
      options.send();
    } else if (type === "flecten.mcp-app.ready" || type === "flecten.mcp-app.left") options.left();
    else return false;
    return true;
  };
}
