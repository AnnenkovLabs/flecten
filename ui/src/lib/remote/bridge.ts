import { z } from "zod";
import { RemoteProjectSchema } from "../../../../shared/remote";
import type { DesktopBridge } from "../desktop";
import { t } from "../i18n.svelte";
import { linesCommands } from "../lines/api";
import type { AgentEvent } from "../types";
import { openWorkspace, request, type Workspace } from "./api";
import { attachments } from "./files";
import { answered } from "./notices";
import { connect } from "./socket";
import { remote } from "./state.svelte";

const listeners = new Set<(event: AgentEvent) => void>();
function emit(event: AgentEvent) {
  for (const listener of [...listeners]) listener(event);
}

let client = "";
let linesHome = "";
let generation = 0;
let pendingSession: string | undefined;
const links = new Map<string, ReturnType<typeof attach>>();
function attach(workspace: Workspace) {
  let timer: ReturnType<typeof setTimeout>;
  let probe = "";
  let phase: typeof remote.phase = "reconnecting";
  const current = () => workspace.id === remote.workspace;
  function report(value: typeof remote.phase) {
    phase = value;
    if (!current()) return;
    remote.phase = phase;
    if (phase === "live") remote.lastSeen = Date.now();
  }
  function release() {
    clearTimeout(timer);
    socket.close();
    links.delete(workspace.id);
  }
  function park() {
    if (workspace.id === linesHome) return;
    clearTimeout(timer);
    probe = crypto.randomUUID();
    socket.send({ type: "status", forRestart: true, syncSessions: true, requestId: probe });
    timer = setTimeout(park, 10000);
  }
  const socket = connect(
    workspace,
    client,
    (event) => {
      if (event.type === "approval.resolved") void answered(event.sessionId, "approval");
      else if (event.type === "question.resolved") void answered(event.sessionId, "question");
      if (event.type === "response" && event.requestId === probe) {
        if (!current() && event.ok) {
          emit({ type: "projects.changed" });
          if ("restartable" in event && event.restartable === true) release();
        }
        return;
      }
      if (!current()) {
        if (
          workspace.id === linesHome &&
          (event.type === "lines.changed" || event.type === "response")
        )
          emit(event);
        if (event.type === "agent.exit") release();
        else if (
          event.type === "session.finished" ||
          event.type === "session.started" ||
          event.type === "session.titled"
        )
          park();
        return;
      }
      emit(event);
      if (event.type === "status" && pendingSession) {
        const id = pendingSession;
        pendingSession = undefined;
        emit({ type: "session.open", id });
      }
    },
    report,
  );
  return {
    send: socket.send,
    forget: socket.forget,
    release,
    park,
    focus() {
      clearTimeout(timer);
      report(phase);
    },
  };
}
export function disconnect() {
  generation++;
  for (const link of links.values()) link.release();
  remote.workspace = "";
  linesHome = "";
}

async function projects() {
  return z
    .object({ projects: z.array(RemoteProjectSchema.extend({ lines: z.boolean().optional() })) })
    .parse(await (await request("/api/projects")).json()).projects;
}
let unsaved = false;
function selectProject(path: string | null, sessionId?: string, initial = false) {
  return show(
    async () => {
      const list = await projects();
      const target = list.find((p) => (path === null ? p.projectless : p.path === path));
      if (!target && !path) throw new Error(t("Could not open project. Select the folder again."));
      return openWorkspace(target?.path ?? String(path), target?.projectless ?? false);
    },
    sessionId,
    initial,
  );
}
/** A folder of an added computer: this one carries the commands there. */
function selectComputerProject(
  location: string,
  path: string,
  projectless?: boolean,
  sessionId?: string,
  initial = false,
) {
  return show(() => openWorkspace(path, projectless, location), sessionId, initial);
}
async function show(open: () => Promise<Workspace>, sessionId?: string, initial = false) {
  const current = ++generation;
  const workspace = await open();
  if (current !== generation) return workspace.cwd;
  // Unsaved files hold the window in its folder, where only a chat of that folder opens.
  if (unsaved && !initial) {
    if (workspace.id !== remote.workspace) emit({ type: "project.blocked" });
    else if (sessionId) emit({ type: "session.open", id: sessionId });
    return workspace.cwd;
  }
  const previous = links.get(remote.workspace);
  if (remote.workspace !== workspace.id) previous?.park();
  pendingSession = sessionId;
  remote.workspace = workspace.id;
  const link = links.get(workspace.id) ?? attach(workspace);
  links.set(workspace.id, link);
  link.focus();
  emit({ type: "project.changed", cwd: workspace.cwd, location: workspace.location ?? null });
  if (!initial) link.send({ type: "hello" });
  return workspace.cwd;
}

export async function startBrowser() {
  client = `web-${crypto.randomUUID()}`;
  const url = new URL(location.href);
  const entries = await projects();
  const home = entries.find((p) => p.lines);
  if (home) {
    const workspace = await openWorkspace(home.path, home.projectless);
    linesHome = workspace.id;
    links.set(workspace.id, attach(workspace));
  }
  const first = entries.find((p) => !p.lines)?.path ?? null;
  const path = url.searchParams.get("project");
  const computer = url.searchParams.get("computer");
  const sessionId = url.searchParams.get("session") ?? undefined;
  if (computer && path)
    // That computer may have been removed since the link was made.
    await selectComputerProject(computer, path, undefined, sessionId, true).catch(() =>
      selectProject(first, undefined, true),
    );
  else await selectProject(path ?? first, sessionId, true);
  url.searchParams.delete("project");
  url.searchParams.delete("session");
  url.searchParams.delete("computer");
  history.replaceState(history.state, "", url);
}

export const browserBridge: DesktopBridge = {
  ...attachments,
  setUnsaved: (value) => {
    unsaved = value;
  },
  selectProject,
  selectComputerProject,
  agent: {
    send(command) {
      const link = links.get(
        linesHome && linesCommands.has(command.type) ? linesHome : remote.workspace,
      );
      if (!link) return false;
      link.send(command);
      return true;
    },
    forget(requestId) {
      for (const link of links.values()) link.forget(requestId);
    },
    onEvent(listener) {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
  },
  async openExternal(url) {
    window.open(url, "_blank", "noopener");
  },
  setInterfaceScale(percentage) {
    document.documentElement.style.zoom = String(percentage / 100);
  },
  setLocale() {},
};

/** The old way to copy, which a page without HTTPS still has. */
async function copyWithoutClipboard(text: string): Promise<void> {
  const focused = document.activeElement;
  const area = document.createElement("textarea");
  area.value = text;
  area.readOnly = true;
  area.style.cssText = "position:fixed;opacity:0";
  document.body.append(area);
  area.select();
  const copied = document.execCommand("copy");
  area.remove();
  if (focused instanceof HTMLElement) focused.focus({ preventScroll: true });
  if (!copied) throw new Error("copy refused");
}

// Plain HTTP on a LAN exposes getRandomValues but lacks randomUUID and the clipboard.
export function installBrowser() {
  if (!navigator.clipboard)
    Object.defineProperty(navigator, "clipboard", {
      value: { writeText: copyWithoutClipboard },
    });
  if (!crypto.randomUUID)
    Object.defineProperty(crypto, "randomUUID", {
      value: () => {
        const bytes = crypto.getRandomValues(new Uint8Array(16));
        bytes[6] = ((bytes[6] ?? 0) & 15) | 64;
        bytes[8] = ((bytes[8] ?? 0) & 63) | 128;
        const hex = Array.from(bytes, (n) => n.toString(16).padStart(2, "0")).join("");
        return [
          hex.slice(0, 8),
          hex.slice(8, 12),
          hex.slice(12, 16),
          hex.slice(16, 20),
          hex.slice(20),
        ].join("-");
      },
    });
  const manifest = document.createElement("link");
  manifest.rel = "manifest";
  manifest.href = "/manifest.webmanifest";
  document.head.append(manifest);
  if ("serviceWorker" in navigator) void navigator.serviceWorker.register("/sw.js");
}
