import { readFile, writeFile } from "node:fs/promises";
import { join } from "node:path";
import { z } from "zod";
import {
  RemoteDeviceSchema, RemotePairingSchema, RemoteSettingsPatchSchema, RemoteStateSchema,
} from "../shared/remote.ts";
import { copyAppImageRuntime } from "./appimage-runtime.ts";
import { call } from "./daemon-client.mjs";

const StateEvent = z.object({ type: z.literal("remote.state"), state: RemoteStateSchema });
const Sent = z.object({ sent: z.number().int().nonnegative() });

async function events(record, signal, emit) {
  const response = await fetch(`${record.url}/v1/remote/events`, {
    headers: { authorization: `Bearer ${record.token}` }, signal,
  });
  if (!response.ok) return;
  const decoder = new TextDecoder();
  let pending = "";
  for await (const chunk of response.body) {
    pending += decoder.decode(chunk, { stream: true });
    for (let end = pending.indexOf("\n\n"); end >= 0; end = pending.indexOf("\n\n")) {
      const block = pending.slice(0, end);
      pending = pending.slice(end + 2);
      if (block.startsWith("data: ")) emit(StateEvent.parse(JSON.parse(block.slice(6))).state);
    }
  }
}

/**
 * An AppImage service runs from a copy in the profile; `resources` is null elsewhere. Brings the
 * copy to this app and says whether it was behind.
 */
export async function refreshRuntimeCopy({ profile, version, resources }, signal) {
  if (!resources) return false;
  const copied = await readFile(join(profile, "runtime", "version"), "utf8").catch((error) => {
    if (error.code !== "ENOENT") throw error;
  });
  if (copied?.trim() === version) return false;
  await copyAppImageRuntime(profile, join(resources, "flecten-agent"), process.env.FLECTEN_UI_DIR, version, signal);
  return true;
}

/** The service removes itself once this file is gone; an update may have renamed it. */
export async function rememberAppImage({ profile, appImage }) {
  if (!appImage) return;
  await writeFile(join(profile, "runtime", "appimage"), appImage).catch((error) => {
    if (error.code !== "ENOENT") throw error;
  });
}

export function remoteBridge({ ipcMain, isTrusted, record, window, handoff, installed, restart, whenIdle }) {
  let controller;
  let current;
  let background;
  let startup = true;
  let lastInput = 0;

  async function refreshService(host, signal) {
    const behind = !host.owned && await refreshRuntimeCopy(installed, signal);
    await rememberAppImage(installed);
    if (!host.owned && !behind && host.version === installed.version) return;
    async function apply() {
      if (signal.aborted || !background) return;
      if (host.owned) {
        // No systemd service survived. Ask the mounted agent to install it and hand off.
        try {
          await call(host, "PATCH", "/v1/remote", { background: true }, 60_000, fetch);
          return;
        } catch (error) {
          if (error.code !== "command_refused") throw error;
        }
      } else {
        const result = await restart();
        if (result === "failed") throw new Error("The updated service did not restart");
        if (result !== "busy") return;
      }
      whenIdle(() => void apply().catch(reportUpdateError));
    }
    await apply();
  }

  function reportUpdateError(error) {
    console.error("[remote] Could not update the background service:", error);
  }

  function connected(state) {
    if (background !== undefined && background !== state.background) handoff(state.background);
    background = state.background;
    if (startup && current) {
      startup = false;
      if (background && installed) void refreshService(current, controller.signal).catch(reportUpdateError);
    }
    const win = window();
    if (win && !win.isDestroyed()) win.webContents.send("remote:state", state);
  }

  async function request(method, path = "", body) {
    return call(await record(), method, `/v1/remote${path}`, body, 60_000, fetch);
  }

  function handle(channel, run) {
    ipcMain.handle(`remote:${channel}`, (event, value) => {
      if (!isTrusted(event)) throw new Error("untrusted sender");
      return run(value);
    });
  }

  handle("state", async () => RemoteStateSchema.parse(await request("GET")));
  handle("change", async (value) => {
    const patch = RemoteSettingsPatchSchema.parse(value);
    const state = RemoteStateSchema.parse(await request("PATCH", "", patch));
    connected(state);
    return state;
  });
  handle("pair", async () => RemotePairingSchema.parse(await request("POST", "/pairings")));
  handle("revoke", async (value) => {
    const id = RemoteDeviceSchema.shape.id.parse(value);
    return RemoteStateSchema.parse(await request("DELETE", `/devices/${encodeURIComponent(id)}`));
  });
  handle("test-push", async () => Sent.parse(await request("POST", "/test-push")));

  function report(active) {
    if (current) void call(current, "POST", "/v1/remote/presence", { active }, 5000, fetch).catch(() => {});
  }

  return {
    connect(record) {
      if (current?.epoch === record.epoch) return;
      controller?.abort();
      controller = new AbortController();
      current = record;
      background = undefined;
      void events(record, controller.signal, connected).catch(() => {});
      if (window()?.isFocused()) report(true);
    },
    presence(win) {
      const input = () => { lastInput = Date.now(); };
      win.webContents.on("before-input-event", input);
      win.webContents.on("before-mouse-event", input);
      win.on("focus", () => report(true));
      win.on("blur", () => report(false));
      win.on("minimize", () => report(false));
      const timer = setInterval(() => {
        if (win.isFocused() && !win.isMinimized() && Date.now() - lastInput < 120_000) report(true);
      }, 60_000);
      win.once("closed", () => clearInterval(timer));
    },
    stop() {
      controller?.abort();
      current = null;
    },
  };
}
