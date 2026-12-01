import { expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { parseSummaryMessage } from "../../ui/src/lib/markdown/sanitize";
import { parseSummaryDestination } from "../../ui/src/lib/markdown/summary-navigation";
import { SETTINGS_SECTIONS } from "../../ui/src/lib/settings/sections";

test("HTML navigation resolves actual settings, panels, the model menu and encoded file locations", () => {
  for (const section of SETTINGS_SECTIONS) {
    expect(parseSummaryDestination(`flecten://settings/${section.id}`)).toEqual({
      kind: "settings",
      section: section.id,
    });
  }
  expect(parseSummaryDestination("flecten://settings/sandbox")).toEqual({
    kind: "settings",
    section: "permissions",
  });
  expect(parseSummaryDestination("flecten://panel/changes")).toEqual({
    kind: "panel",
    panel: "changes",
  });
  expect(parseSummaryDestination("flecten://models")).toEqual({ kind: "models" });
  expect(
    parseSummaryDestination(
      "flecten://file?path=docs%2F%D0%9C%D0%BE%D0%B9%20%D1%84%D0%B0%D0%B9%D0%BB.md&line=42",
    ),
  ).toEqual({ kind: "file", path: "docs/Мой файл.md", line: 42 });
  expect(parseSummaryDestination("flecten://file?path=README.md")).toEqual({
    kind: "file",
    path: "README.md",
  });
});

test("the frame boundary rejects commands, unknown destinations and malformed file parameters", () => {
  const envelope = {
    type: "flecten-summary",
    version: 1,
    kind: "action",
    action: "navigate",
  } as const;
  expect(parseSummaryMessage({ ...envelope, payload: "flecten://settings/mcp" })).toEqual({
    ...envelope,
    destination: { kind: "settings", section: "mcp" },
  });
  for (const payload of [
    "https://example.com",
    "javascript:alert(1)",
    "file:///etc/passwd",
    "flecten://run?command=rm",
    "flecten://settings/missing",
    "flecten://panel/__proto__",
    "flecten://settings/mcp?save=true",
    "flecten://user@settings/mcp",
    "flecten://settings/mcp#x",
    "flecten://file",
    "flecten://file?path=",
    "flecten://file?path=%00",
    "flecten://file?path=a&path=b",
    "flecten://file?path=a&command=run",
    "flecten://file?path=a&line=1&line=2",
    "flecten://file?path=a&line=0",
    "flecten://file?path=a&line=1.5",
    "flecten://file?path=a&line=no",
    "flecten://file?path=a&line=1000001",
    "flecten://models?send=true",
    "x".repeat(4001),
  ]) {
    expect(parseSummaryMessage({ ...envelope, payload }), payload).toBeNull();
  }
});

test("summary-interactions gates actions on trusted observed gestures over the MessageChannel port", () => {
  const source = readFileSync(join(import.meta.dir, "../../shell/summary-interactions.js"), "utf8");
  const listeners = new Map<string, (event: unknown) => void>();
  const posted: unknown[] = [];
  const fakeEventProto = {
    get eventPhase() {
      return (this as { phase?: number }).phase ?? 2;
    },
  };
  const create = new Function(
    "globalThis",
    "navigator",
    "Event",
    `${source}; return createSummaryInteractions;`,
  ) as (
    g: Record<string, unknown>,
    nav: unknown,
    ev: unknown,
  ) => (r: { addEventListener(name: string, fn: (event: unknown) => void): void }) => {
    attach(port: { postMessage(msg: unknown): void }): void;
    sendAction(event: unknown, action: string, payload: string): boolean;
  };
  const nav = {
    userActivation: Object.create({
      get isActive() {
        return true;
      },
    }),
  };
  const mounted = create({}, nav, { prototype: fakeEventProto })({
    addEventListener: (name, fn) => listeners.set(name, fn),
  });
  mounted.attach({ postMessage: (msg) => posted.push(msg) });

  const synthetic = Object.create(fakeEventProto);
  synthetic.isTrusted = false;
  listeners.get("click")?.(synthetic);
  expect(mounted.sendAction(synthetic, "navigate", "flecten://models")).toBe(false);
  expect(posted).toEqual([]);

  const trusted = Object.create(fakeEventProto);
  trusted.isTrusted = true;
  listeners.get("click")?.(trusted);
  expect(mounted.sendAction(trusted, "navigate", "flecten://models")).toBe(true);
  expect(mounted.sendAction(trusted, "navigate", "flecten://models")).toBe(false);
  expect(posted).toEqual([{ kind: "action", action: "navigate", payload: "flecten://models" }]);
});
