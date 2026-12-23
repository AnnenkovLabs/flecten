import { existsSync, mkdirSync, realpathSync, statSync } from "node:fs";
import { dirname, isAbsolute, join, resolve, sep, win32 } from "node:path";
import { createRequire } from "node:module";
import { z } from "zod";
import { openInEditor } from "./editors.mjs";

const { canonicalProjectPath, sameProjectPath, readProjectIndex, selectProject, removeProject } = createRequire(import.meta.url)("../shared/project-index.cjs");
const ComputerLocation = z.string().regex(/^pc_[0-9a-f]{16}$/);
const ComputerPath = z.string().min(1).max(4096).refine(win32.isAbsolute);
const SessionId = z.string().max(128).optional();

function isWithinRoot(root, target, platform = process.platform) {
  if (sameProjectPath(root, target, platform)) return true;
  const slash = platform === "win32" ? "\\" : sep;
  const prefix = root.endsWith(slash) ? root : `${root}${slash}`;
  if (platform === "win32") return target.toLowerCase().startsWith(prefix.toLowerCase());
  return target.startsWith(prefix);
}

/** Validates and canonicalizes a path before revealing it in the OS file manager. */
export function resolveRevealPath(rawPath, cwd, allowedRoots, platform = process.platform) {
  if (typeof rawPath !== "string" || rawPath.trim().length === 0 || rawPath.length > 4096 || rawPath.includes("\0")) {
    throw new Error("Invalid path");
  }
  const candidate = isAbsolute(rawPath) ? rawPath : resolve(cwd, rawPath);
  const target = realpathSync.native(candidate);
  const roots = [];
  for (const root of allowedRoots) {
    if (typeof root !== "string" || !root) continue;
    try {
      roots.push(realpathSync.native(root));
    } catch {
      /* Skip saved folders that no longer exist on disk. */
    }
  }
  if (!roots.some((root) => isWithinRoot(root, target, platform))) {
    throw new Error("Path is outside allowed project folders");
  }
  return { target, isDirectory: statSync(target).isDirectory() };
}

function usableLegacyCwd(legacyCwd, platform = process.platform, env = process.env, execPath = process.execPath) {
  if (!legacyCwd) return false;
  if (platform !== "win32") return true;
  const root = env.SystemRoot ?? env.WINDIR ?? "C:\\Windows";
  const systemDirs = [root, `${root}\\System32`, `${root}\\SysWOW64`, dirname(execPath)];
  return !systemDirs.some((dir) => sameProjectPath(legacyCwd, dir, "win32"));
}

/** The shell owns folder selection; project content remains in the sidecar. */
export function projectSelection(profile, initial, legacyCwd) {
  const scratch = join(profile, "projectless");
  mkdirSync(scratch, { recursive: true, mode: 0o700 });
  let selected;
  if (initial) selected = selectProject(profile, initial).selected;
  else if (existsSync(join(profile, "projects.json"))) selected = readProjectIndex(profile).selected;
  else {
    let previous = null;
    if (usableLegacyCwd(legacyCwd) && existsSync(join(profile, "flecten.config.json"))) {
      try { previous = canonicalProjectPath(legacyCwd); }
      catch { /* An unavailable legacy folder opens without a project. */ }
    }
    // Persist an empty selection too, so a fresh profile cannot look like a legacy install later.
    selected = selectProject(profile, previous).selected;
  }
  if (selected) {
    try {
      canonicalProjectPath(selected);
      selected = selectProject(profile, selected).selected;
    }
    catch { selected = selectProject(profile, null).selected; }
  }
  return {
    get cwd() { return selected ?? scratch; },
    get projectless() { return selected === null; },
    roots() {
      const saved = readProjectIndex(profile).projects.map((project) => project.path);
      return [this.cwd, ...saved];
    },
    select(path) {
      selected = selectProject(profile, path).selected;
      return this.cwd;
    },
    remove(path) {
      const index = removeProject(profile, path);
      const changed = sameProjectPath(selected, path);
      if (changed) selected = index.selected;
      return changed;
    },
  };
}

export function registerProjectIpc({ ipcMain, dialog, BrowserWindow, shell, isTrusted, selection, switchProject, switchRemoteProject, location, refresh }) {
  ipcMain.handle("flecten:choose-project", async (event) => {
    if (!isTrusted(event)) return null;
    const win = BrowserWindow.fromWebContents(event.sender);
    const result = await dialog.showOpenDialog(win, { properties: ["openDirectory"] });
    const selected = result.canceled ? undefined : result.filePaths[0];
    if (!selected) return null;
    return switchProject(selected);
  });
  ipcMain.handle("flecten:pick-module", async (event) => {
    if (!isTrusted(event)) return null;
    const win = BrowserWindow.fromWebContents(event.sender);
    const result = await dialog.showOpenDialog(win, { properties: ["openDirectory"] });
    return result.canceled ? null : (result.filePaths[0] ?? null);
  });
  ipcMain.handle("flecten:select-project", (event, path, sessionId) => {
    if (!isTrusted(event)) throw new Error("Untrusted window");
    if (path !== null && typeof path !== "string") throw new Error("Invalid project path");
    if (!SessionId.safeParse(sessionId).success) throw new Error("Invalid session id");
    return switchProject(path, sessionId);
  });
  ipcMain.handle("flecten:select-server-project", (event, path, sessionId) => {
    if (!isTrusted(event)) throw new Error("Untrusted window");
    if (typeof path !== "string" || !isAbsolute(path)) throw new Error("Invalid project path");
    if (!SessionId.safeParse(sessionId).success) throw new Error("Invalid session id");
    return switchRemoteProject("server", path, false, sessionId);
  });
  ipcMain.handle("flecten:select-computer-project", (event, computer, path, projectless, sessionId) => {
    if (!isTrusted(event)) throw new Error("Untrusted window");
    if (!ComputerLocation.safeParse(computer).success) throw new Error("Invalid computer id");
    if (!ComputerPath.safeParse(path).success) throw new Error("Invalid project path");
    if (typeof projectless !== "boolean") throw new Error("Invalid projectless flag");
    if (!SessionId.safeParse(sessionId).success) throw new Error("Invalid session id");
    return switchRemoteProject(computer, path, projectless, sessionId);
  });
  ipcMain.handle("flecten:remove-project", (event, path) => {
    if (!isTrusted(event) || typeof path !== "string") throw new Error("Invalid project path");
    if (selection.remove(path) && location() === null) switchProject(null);
    else refresh();
  });
  ipcMain.handle("flecten:reveal-path", async (event, path) => {
    if (!isTrusted(event)) throw new Error("Untrusted window");
    if (location() !== null) throw new Error("This folder is on another computer.");
    const resolved = resolveRevealPath(path, selection.cwd, selection.roots());
    if (resolved.isDirectory) {
      const error = await shell.openPath(resolved.target);
      if (error) throw new Error(error);
      return;
    }
    shell.showItemInFolder(resolved.target);
  });
  ipcMain.handle("flecten:open-in-editor", (event, path, line) => {
    if (!isTrusted(event)) throw new Error("Untrusted window");
    if (location() !== null) throw new Error("This folder is on another computer.");
    if (line !== undefined && !(Number.isInteger(line) && line > 0)) throw new Error("Invalid line");
    // The open project and, for a worktree kept elsewhere, the other saved ones.
    const resolved = resolveRevealPath(path, selection.cwd, selection.roots());
    return openInEditor(resolved.target, line);
  });
}
