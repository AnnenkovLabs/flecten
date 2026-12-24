// Serves the empty document a widget (MCP Apps) is written into, with the CSP its server declared.
// Specification 2026-01-26, "Content Security Policy Enforcement".

// Transport only: it takes the HTML once from the window that embeds it. The pagehide listener is added after
// document.open, which drops all earlier ones, so a widget that navigates its frame away is noticed.
export const MCP_APP_FRAME_DOCUMENT = `<!doctype html><html><head><meta charset="utf-8"></head><body><script>
addEventListener('message',function initialize(event){
  if(event.source!==parent||event.data?.type!=='flecten.mcp-app.html'||typeof event.data.html!=='string'||event.data.html.length>9*1024*1024)return;
  removeEventListener('message',initialize);
  document.open();
  addEventListener('pagehide',function(){parent.postMessage({type:'flecten.mcp-app.left'},'*')});
  document.write('<!DOCTYPE html><meta name="color-scheme" content="dark">');
  document.write(event.data.html);
  document.close();
});
parent.postMessage({type:'flecten.mcp-app.ready'},'*');
</script></body></html>`;

// A whole host source: scheme, host (one leading `*.` allowed), port, path. Anything else is dropped, so a server
// cannot smuggle a second directive or a keyword into the header.
const HOST_SOURCE =
  /^(https|wss|http|ws):\/\/(\[::1\]|(?:\*\.)?[a-z0-9-]+(?:\.[a-z0-9-]+)*)(?::(?:\d{1,5}|\*))?(?:\/[a-z0-9\-._~%!$&()*+=:@/]*)?$/i;

function loopback(host) {
  return host === "localhost" || host === "127.0.0.1" || host === "[::1]" || host.endsWith(".localhost");
}

function sources(list) {
  if (!Array.isArray(list)) return [];
  return list.slice(0, 100).filter((value) => {
    if (typeof value !== "string" || value.length > 512) return false;
    const match = HOST_SOURCE.exec(value);
    if (!match) return false;
    const scheme = match[1].toLowerCase();
    return scheme === "https" || scheme === "wss" || loopback(match[2].toLowerCase());
  });
}

/** `sameOrigin` is false where the frame would share the origin of the app: then 'self' stands for nothing. */
export function mcpAppCsp(csp, { sameOrigin = true } = {}) {
  const connect = sources(csp?.connectDomains);
  const resource = sources(csp?.resourceDomains);
  const frame = sources(csp?.frameDomains);
  const base = sources(csp?.baseUriDomains);
  const self = sameOrigin ? ["'self'"] : [];
  const directive = (name, values) => `${name} ${values.length ? values.join(" ") : "'none'"}`;
  return [
    "default-src 'none'",
    // Same as the reference host: eval, blobs and workers run code the widget already carries, inside its own origin.
    directive("script-src", [...self, "'unsafe-inline'", "'unsafe-eval'", "blob:", "data:", ...resource]),
    directive("worker-src", [...self, "blob:", ...resource]),
    directive("style-src", [...self, "'unsafe-inline'", "blob:", "data:", ...resource]),
    directive("img-src", [...self, "data:", "blob:", ...resource]),
    // The fonts of the app reach the widget as data URLs.
    directive("font-src", [...self, "data:", "blob:", ...resource]),
    directive("media-src", [...self, "data:", "blob:", ...resource]),
    directive("connect-src", connect.length ? [...self, ...connect] : []),
    directive("frame-src", frame),
    "object-src 'none'",
    directive("base-uri", base.length ? base : self),
    directive("form-action", self),
    `sandbox allow-scripts${sameOrigin ? " allow-same-origin" : ""} allow-forms`,
  ].join("; ");
}

/** Camera, microphone and location are never offered; writing to the clipboard only when asked for. */
export function mcpAppPermissionsPolicy(permissions) {
  return `camera=(), microphone=(), geolocation=(), clipboard-write=(${permissions?.clipboardWrite ? "self" : ""})`;
}

function declared(param) {
  if (!param || param.length > 64 * 1024) return {};
  try {
    const value = JSON.parse(Buffer.from(param, "base64url").toString("utf8"));
    return value && typeof value === "object" ? value : {};
  } catch {
    return {};
  }
}

export function handleMcpAppProtocol(request, options) {
  const url = new URL(request.url);
  if (!/^[a-f0-9]{32}$/.test(url.host) || (url.pathname !== "/" && url.pathname !== "")) {
    return new Response("Not found", { status: 404 });
  }
  const meta = declared(url.searchParams.get("csp"));
  return new Response(MCP_APP_FRAME_DOCUMENT, {
    headers: {
      "content-type": "text/html; charset=utf-8",
      "content-security-policy": mcpAppCsp(meta.csp, options),
      "permissions-policy": mcpAppPermissionsPolicy(meta.permissions),
      "referrer-policy": "no-referrer",
      "cache-control": "no-store",
    },
  });
}
