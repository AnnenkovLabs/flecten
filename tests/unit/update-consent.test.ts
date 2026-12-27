import { afterAll, describe, expect, test } from "bun:test";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { tmpdir } from "node:os";
import { join } from "node:path";

const require = createRequire(import.meta.url);
const { installConsent, interruptedWork } = require("../../shell/update-consent.mjs");
const { daemonRecordPath } = require("../../shared/daemon-protocol.cjs");
const { DAEMON_PROTOCOL_VERSION } = require("../../shared/daemon-protocol.cjs");

const profile = mkdtempSync(join(tmpdir(), "update-consent-"));
afterAll(() => rmSync(profile, { recursive: true, force: true }));

function daemon(owned: boolean) {
  writeFileSync(
    daemonRecordPath(profile),
    JSON.stringify({
      name: "flectend",
      pid: process.pid,
      url: "http://127.0.0.1:9",
      token: "t".repeat(64),
      protocolVersion: DAEMON_PROTOCOL_VERSION,
      version: "1.0.0",
      epoch: "e",
      startedAt: "now",
      owned,
    }),
  );
}

/** A daemon with one idle folder, one at work and one whose work is on a server. */
const fetch = async (url: string) => {
  const reply = (body: unknown) => Response.json(body);
  if (url.endsWith("/v1/hello")) return reply({ protocolVersion: DAEMON_PROTOCOL_VERSION });
  if (url.endsWith("/v1/workspaces")) {
    return reply({
      workspaces: [
        { id: "idle", state: "running" },
        { id: "busy", state: "running" },
        { id: "far", state: "running", location: { kind: "server" } },
      ],
    });
  }
  const busy = url.includes("/busy/");
  return reply({
    ok: true,
    restartable: !busy,
    work: { chats: busy ? 1 : 0, tasks: busy ? 2 : 0, terminals: 0 },
  });
};

function consent(unsaved: boolean, work: object | null, answers: number[]) {
  const asked: Array<{ buttons: string[]; detail?: string }> = [];
  const win = { isDestroyed: () => false, webContents: { executeJavaScript: async () => unsaved } };
  const dialog = {
    showMessageBox: async (_win: unknown, options: { buttons: string[]; detail?: string }) => {
      asked.push(options);
      return { response: answers.shift() };
    },
  };
  const flow = installConsent({
    window: () => win,
    dialog,
    locale: () => "en",
    work: async () => work,
  });
  return { flow, asked };
}

describe("asking before an update is installed", () => {
  test("counts only the work that an install cuts off", async () => {
    daemon(true);
    expect(await interruptedWork(profile, { platform: "linux", fetch })).toEqual({
      chats: 1,
      tasks: 2,
      terminals: 0,
    });
    daemon(false);
    expect(await interruptedWork(profile, { platform: "linux", fetch })).toBeNull();
    expect(await interruptedWork(profile, { platform: "win32", fetch })).toEqual({
      chats: 1,
      tasks: 2,
      terminals: 0,
    });
  });

  test("asks nothing when nothing is at stake", async () => {
    const { flow, asked } = consent(false, null, []);
    expect(await flow.ask()).toBe(true);
    expect(asked).toEqual([]);
  });

  test("keeps the unsaved files or the work when the person says so", async () => {
    const keep = consent(true, { chats: 1 }, [0]);
    expect(await keep.flow.ask()).toBe(false);
    expect(keep.asked).toHaveLength(1);

    const later = consent(true, { chats: 1, terminals: 0 }, [1, 1]);
    expect(await later.flow.ask()).toBe(false);
    expect(later.asked[1]?.detail).toBe("Chats at work: 1");
    expect(later.flow.discarding()).toBe(false);
  });

  test("lets the window close without a second question after a yes", async () => {
    const { flow } = consent(true, { chats: 1 }, [1, 0]);
    expect(await flow.ask()).toBe(true);
    expect(flow.discarding()).toBe(true);
    flow.cancel();
    expect(flow.discarding()).toBe(false);
  });
});
