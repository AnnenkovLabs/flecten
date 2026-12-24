import { describe, expect, test } from "bun:test";
import type { McpToolView } from "../../shared/mcp";
import {
  handleMcpAppProtocol,
  MCP_APP_FRAME_DOCUMENT,
  mcpAppCsp,
  mcpAppPermissionsPolicy,
} from "../../shell/mcp-app-protocol.mjs";
import { frameHandshake } from "../../ui/src/lib/mcp/app-frame";
import { callRule } from "../../ui/src/lib/mcp/app-host";

const directives = (csp: string) =>
  Object.fromEntries(
    csp.split(";").map((part) => {
      const [name, ...values] = part.trim().split(" ");
      return [name ?? "", values.join(" ")];
    }),
  );

const host = "0123456789abcdef0123456789abcdef";
const url = (meta: unknown) =>
  `flecten-app://${host}/?csp=${Buffer.from(JSON.stringify(meta)).toString("base64url")}`;

describe("MCP widget frame policy", () => {
  test("no metadata gives the restrictive defaults of the specification", () => {
    const policy = directives(mcpAppCsp(undefined));
    expect(policy["default-src"]).toBe("'none'");
    expect(policy["script-src"]).toBe("'self' 'unsafe-inline' 'unsafe-eval' blob: data:");
    expect(policy["worker-src"]).toBe("'self' blob:");
    expect(policy["connect-src"]).toBe("'none'");
    expect(policy["frame-src"]).toBe("'none'");
    expect(policy["object-src"]).toBe("'none'");
    expect(policy["base-uri"]).toBe("'self'");
    expect(policy["form-action"]).toBe("'self'");
    expect(policy.sandbox).toBe("allow-scripts allow-same-origin allow-forms");
    expect(policy["frame-ancestors"]).toBeUndefined();
  });

  test("each list opens only its own directives", () => {
    const policy = directives(
      mcpAppCsp({
        connectDomains: ["https://api.example.com", "wss://live.example.com:443"],
        resourceDomains: ["https://*.cdn.example.com"],
        frameDomains: ["https://video.example.com"],
        baseUriDomains: ["https://base.example.com"],
      }),
    );
    expect(policy["connect-src"]).toBe("'self' https://api.example.com wss://live.example.com:443");
    expect(policy["style-src"]).toBe(
      "'self' 'unsafe-inline' blob: data: https://*.cdn.example.com",
    );
    for (const name of ["script-src", "worker-src"])
      expect(policy[name]).toContain("https://*.cdn.example.com");
    for (const name of ["img-src", "font-src", "media-src"])
      expect(policy[name]).toBe("'self' data: blob: https://*.cdn.example.com");
    expect(policy["frame-src"]).toBe("https://video.example.com");
    expect(policy["base-uri"]).toBe("https://base.example.com");
  });

  test("a domain that is not one host source is dropped", () => {
    const hostile = [
      "https://a.com; script-src *",
      "https://a.com https://b.com",
      "https://a.com,https://b.com",
      "'unsafe-eval'",
      "*",
      "https:",
      "data:",
      "http://example.com",
      "ws://example.com",
      "https://a.com/\r\nX-Injected: 1",
      'https://a.com"',
      "https://user@a.com",
    ];
    const csp = mcpAppCsp({ connectDomains: hostile, resourceDomains: hostile });
    expect(csp).toBe(mcpAppCsp(undefined));
    expect(
      directives(mcpAppCsp({ connectDomains: ["http://127.0.0.1:3000"] }))["connect-src"],
    ).toBe("'self' http://127.0.0.1:3000");
  });

  test("without an origin of its own the frame gets neither self nor same-origin", () => {
    const csp = mcpAppCsp(undefined, { sameOrigin: false });
    expect(csp).not.toContain("'self'");
    expect(directives(csp).sandbox).toBe("allow-scripts allow-forms");
  });

  test("only clipboard writing can be asked for", () => {
    expect(mcpAppPermissionsPolicy({ camera: {}, microphone: {}, geolocation: {} })).toBe(
      "camera=(), microphone=(), geolocation=(), clipboard-write=()",
    );
    expect(mcpAppPermissionsPolicy({ clipboardWrite: {} })).toContain("clipboard-write=(self)");
  });

  test("the protocol answers one path of a hashed server host with these headers", async () => {
    const response = handleMcpAppProtocol(
      new Request(url({ csp: { connectDomains: ["https://api.example.com", "bad;"] } })),
    );
    expect(response.status).toBe(200);
    expect(response.headers.get("content-security-policy")).toContain(
      "connect-src 'self' https://api.example.com;",
    );
    expect(await response.text()).toBe(MCP_APP_FRAME_DOCUMENT);
    const garbled = handleMcpAppProtocol(new Request(`flecten-app://${host}/?csp=%%%`));
    expect(garbled.headers.get("content-security-policy")).toContain("connect-src 'none'");
    expect(handleMcpAppProtocol(new Request(`flecten-app://${host}/other`)).status).toBe(404);
    expect(handleMcpAppProtocol(new Request("flecten-app://linear/")).status).toBe(404);
  });
});

describe("MCP widget frame handshake", () => {
  const run = () => {
    const calls: string[] = [];
    const handle = frameHandshake({
      send: () => calls.push("send"),
      left: () => calls.push("left"),
    });
    return { calls, handle };
  };

  test("the HTML is handed over once; a second load never gets it", () => {
    const { calls, handle } = run();
    expect(handle({ type: "flecten.mcp-app.ready" })).toBe(true);
    expect(handle({ type: "flecten.mcp-app.ready" })).toBe(true);
    expect(calls).toEqual(["send", "left"]);
  });

  test("leaving ends the widget; messages of the bridge pass through", () => {
    const { calls, handle } = run();
    handle({ type: "flecten.mcp-app.ready" });
    expect(handle({ jsonrpc: "2.0", method: "ui/initialize" })).toBe(false);
    expect(handle(null)).toBe(false);
    handle({ type: "flecten.mcp-app.left" });
    expect(calls).toEqual(["send", "left"]);
  });
});

describe("MCP widget tool calls", () => {
  const tool = (extra: Partial<McpToolView> = {}): McpToolView => ({
    id: "mcp_demo_run",
    name: "run",
    title: "Run",
    description: "",
    access: "default",
    ...extra,
  });
  const none = { tools: new Set<string>(), hosts: new Set<string>() };

  test("runs without a question only what the person allowed or what is harmless", () => {
    expect(callRule(undefined, none)).toBe("refuse");
    expect(callRule(tool({ access: "off", readOnly: true }), none)).toBe("refuse");
    expect(callRule(tool({ access: "allow", destructive: true }), none)).toBe("allow");
    expect(callRule(tool(), { ...none, tools: new Set(["run"]) })).toBe("allow");
    expect(callRule(tool({ readOnly: true }), none)).toBe("allow");
    expect(callRule(tool({ appOnly: true }), none)).toBe("allow");
    expect(callRule(tool(), none)).toBe("ask");
    expect(callRule(tool({ free: true }), none)).toBe("allow");
    expect(callRule(tool({ free: true, destructive: true }), none)).toBe("ask");
    expect(callRule(tool({ free: true, access: "ask" }), none)).toBe("ask");
    expect(callRule(tool({ appOnly: true, destructive: true }), none)).toBe("ask");
    expect(callRule(tool({ readOnly: true, access: "ask" }), none)).toBe("ask");
  });
});
