import { randomUUID } from "node:crypto";
import { call, locateDaemon } from "./daemon-client.mjs";
import { dialogCopy, updateDialogCopy } from "./dialog-copy.mjs";

/** The window's own guards of unsaved files cancel this event, as they cancel a real close. */
const UNSAVED = '!window.dispatchEvent(new Event("beforeunload", { cancelable: true }))';
/** The daemon waits 1.75s for reads and 2s for a runtime before it answers. */
const ASK_MS = 5_000;

/**
 * What installing now would cut off: null when nothing, otherwise the counts. A workspace that
 * does not answer counts as work: silence is not proof of idleness.
 */
export async function interruptedWork(profile, { platform = process.platform, fetch = globalThis.fetch } = {}) {
  const found = await locateDaemon(profile, { fetch });
  // A system service outlives an install, except on Windows, whose installer ends it.
  if (!found || (!found.record.owned && platform !== "win32")) return null;
  const ask = (method, path, body) => call(found.record, method, path, body, ASK_MS, fetch);
  const { workspaces } = await ask("GET", "/v1/workspaces");
  const total = { chats: 0, tasks: 0, terminals: 0 };
  let busy = false;
  // Folders of a server or another computer work there, and go on without this app.
  const here = workspaces.filter((one) => !one.location && one.state === "running");
  await Promise.all(here.map(async (one) => {
    const probe = { type: "status", forRestart: true, requestId: `update-${randomUUID()}` };
    const reply = await ask("POST", `/v1/workspaces/${one.id}/commands`, probe).catch(() => null);
    if (reply?.ok === true && reply.restartable === true) return;
    busy = true;
    for (const key of Object.keys(total)) total[key] += reply?.work?.[key] ?? 0;
  }));
  return busy ? total : null;
}

/**
 * The questions before an update is installed: first about unsaved files, then about work that
 * would be cut off. With neither there is no question.
 */
export function installConsent({ window, dialog, locale, work }) {
  let discard = false;
  let asking = null;

  async function choose(win, options) {
    return (await dialog.showMessageBox(win, { type: "question", noLink: true, ...options })).response;
  }

  async function ask() {
    const win = window();
    if (!win || win.isDestroyed()) return false;
    const unsaved = await win.webContents.executeJavaScript(UNSAVED);
    // 1 is "Close without saving".
    if (unsaved && await choose(win, { ...dialogCopy(locale()), defaultId: 0, cancelId: 0 }) !== 1) return false;
    const busy = await work().catch((error) => {
      console.error("[update] Could not ask the service about its work:", error);
      return {};
    });
    if (busy) {
      const copy = updateDialogCopy(locale());
      const lines = ["chats", "tasks", "terminals"].filter((key) => busy[key]).map((key) => `${copy[key]}: ${busy[key]}`);
      const answer = await choose(win, {
        title: copy.title, message: copy.message, detail: lines.join("\n") || copy.other,
        buttons: copy.buttons, defaultId: 1, cancelId: 1,
      });
      if (answer !== 0) return false;
    }
    discard = unsaved;
    return true;
  }

  return {
    ask: () => (asking ??= ask().finally(() => { asking = null; })),
    discarding: () => discard,
    cancel: () => { discard = false; },
  };
}
