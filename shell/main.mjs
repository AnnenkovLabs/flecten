import { registerCloseConfirmation, registerLocaleIpc } from "./dialog-copy.mjs";
import { productEnv } from "../shared/environment.cjs";
import { existsSync, writeFileSync } from "node:fs";
import { readFile } from "node:fs/promises";
import { createRequire } from "node:module";
import { tmpdir } from "node:os";
import { dirname, extname, join, normalize, sep } from "node:path";
import { fileURLToPath } from "node:url";
import electron from "electron";
import { cleanupAttachmentTempDirs, registerAttachmentIpc } from "./attachments.mjs";
import { registerSecretClipboard } from "./secret-clipboard.mjs";
import { createAgentBridge } from "./agent-bridge.mjs";
import { notifications } from "./notify.mjs";
import { resolveAgentLaunch } from "./agent-process.mjs";
import { bundledAgent, smokeRenderer } from "./packaged-smoke.mjs";
import { computerFiles } from "./computer-files.mjs";
import { handleSummaryProtocol } from "./summary-protocol.mjs";
import { handleMcpAppProtocol } from "./mcp-app-protocol.mjs";
import { remoteBridge } from "./remote-bridge.mjs";
import { captureWhenLoaded } from "./screenshot.mjs";
import { installSessionLinks } from "./deep-links.mjs";
import { projectSelection, registerProjectIpc } from "./projects.mjs";
import { installUpdateRuntime } from "./update-runtime.mjs";
import { migrateRendererPreferences, preferenceMigrationDocument } from "./renderer-preferences.mjs";
import { createShellTelemetry } from "./telemetry.mjs";
import { registerQuitLifecycle, registerWindowRecovery } from "./window-recovery.mjs";
import {
  claimSingleInstance,
  DEFAULT_BOUNDS,
  focusWindow,
  MIN_SIZE,
  preserveUserData,
  rememberBounds,
  restoredBounds,
} from "./window-state.mjs";

const { app, BrowserWindow, WebContentsView, clipboard, dialog, ipcMain, Menu, Notification, nativeTheme, protocol, screen, shell } =
  electron;
const require = createRequire(import.meta.url);
const { sameProjectPath } = require("../shared/project-index.cjs");
const { isTrustedSenderUrl, validateAgentCommand } = require("./preload.cjs");

const shellDir = dirname(fileURLToPath(import.meta.url));
const repoRoot = normalize(join(shellDir, ".."));
const uiRoot = normalize(join(repoRoot, "ui/dist"));
const devUrl = productEnv("DEV_URL");
const devOrigin = devUrl ? new URL(devUrl).origin : null;
let agentCwd;
const screenshotPath = process.argv.includes("--shot") ? join(tmpdir(), "flecten-ui.png") : null;
const headless = productEnv("HEADLESS") === "1";
const smoke = productEnv("SMOKE") === "1";
const smokeOut = productEnv("SMOKE_OUT");
const windowActions = new Set(["minimize", "maximize", "close"]);
const commandTypes = new Set(require("./agent-commands.json"));
const automated = headless || smoke || screenshotPath !== null;
preserveUserData(app);
if (process.platform === "win32") app.setAppUserModelId("dev.flecten.app");
if (smoke && smokeOut) app.setPath("userData", join(dirname(smokeOut), "profile"));
let mainWindow = null;
const primary = claimSingleInstance(app, () => focusWindow(mainWindow), automated);
if (!primary) app.exit(0);
const selection = projectSelection(app.getPath("userData"), productEnv("CWD"), process.cwd());
agentCwd = selection.cwd;
function isTrustedIpcSender(event) {
  if (!mainWindow || mainWindow.isDestroyed()) return false;
  if (!event.sender || event.sender.id !== mainWindow.webContents.id) return false;
  if (event.senderFrame !== mainWindow.webContents.mainFrame) return false;
  return isTrustedSenderUrl(event.senderFrame.url, devOrigin);
}

protocol.registerSchemesAsPrivileged([
  { scheme: "liquid", privileges: { standard: true, secure: true, supportFetchAPI: true } },
  { scheme: "flecten", privileges: { standard: true, secure: true, supportFetchAPI: true } },
  { scheme: "flecten-summary", privileges: { standard: true, secure: true, supportFetchAPI: true } },
  { scheme: "flecten-app", privileges: { standard: true, secure: true, supportFetchAPI: true } },
  { scheme: "flecten-media", privileges: { standard: true, secure: true, supportFetchAPI: true, stream: true, corsEnabled: true } },
]);

nativeTheme.themeSource = "dark";

const contentTypeByExtension = {
  ".css": "text/css; charset=utf-8",
  ".html": "text/html; charset=utf-8",
  ".ico": "image/x-icon",
  ".js": "text/javascript; charset=utf-8",
  ".json": "application/json; charset=utf-8",
  ".png": "image/png",
  ".svg": "image/svg+xml",
  ".ttf": "font/ttf",
  ".woff": "font/woff",
  ".woff2": "font/woff2",
};

function isInsideUi(filePath) {
  return filePath === uiRoot || filePath.startsWith(`${uiRoot}${sep}`);
}

async function handleProtocol(request) {
  if (new URL(request.url).pathname === "/profile-migration")
    return preferenceMigrationDocument(request);
  const pathname = decodeURIComponent(new URL(request.url).pathname);
  const filePath = normalize(join(uiRoot, pathname));
  if (!isInsideUi(filePath)) {
    return new Response("Not found", { status: 404 });
  }

  try {
    const data = await readFile(filePath);
    const contentType = contentTypeByExtension[extname(filePath).toLowerCase()];
    return new Response(data, {
      headers: contentType ? { "content-type": contentType } : undefined,
    });
  } catch {
    return new Response("Not found", { status: 404 });
  }
}

let interfaceLocale = "en";
let smokeAgent = null;
let updateRuntime = null;
let lastStatus = null;
let smokeDone = false;
let pendingSession = null;
let agentLocation = null;
let agentProjectless = false;
const shellTelemetry = createShellTelemetry({ sendToAgent: (command) => sendToAgent(command), packaged: app.isPackaged });
const trackedDialog = shellTelemetry.wrapDialog(dialog);
const sessionLinks = installSessionLinks({ app, automated, emit: (message) => { if (message?.type === "session.open") shellTelemetry.onDeepLink(); sendToRenderer(message); }, focus: () => focusWindow(mainWindow), openProject: (path) => {
  if (agentLocation === null && sameProjectPath(agentCwd, path)) return false;
  switchProject(path);
  return true;
} });
function switchProject(path, sessionId) {
  const cwd = selection.select(path);
  return switchRemoteProject(null, cwd, selection.projectless, sessionId);
}

function switchRemoteProject(location, path, projectless, sessionId) {
  agentLocation = location;
  agentProjectless = projectless;
  agentCwd = path;
  pendingSession = sessionId ?? null;
  bridge.park();
  if (mainWindow) {
    sendToRenderer({ type: "project.changed", cwd: agentCwd, location: agentLocation });
    // A live workspace has already emitted its boot status. Ask it for a fresh one.
    bridge.send({ type: "hello" });
  }
  return agentCwd;
}

function finishSmoke(result) {
  if (!smoke || smokeDone) return;
  smokeDone = true;
  try {
    if (!smokeOut) throw new Error("FLECTEN_SMOKE_OUT is not set");
    writeFileSync(smokeOut, `${JSON.stringify({ ...result, agent: smokeAgent })}\n`);
    app.quit();
  } catch (error) {
    console.error(`[smoke] ${error instanceof Error ? error.message : String(error)}`);
    app.exit(1);
  }
}

function sendToRenderer(message) {
  if (mainWindow && !mainWindow.isDestroyed()) {
    mainWindow.webContents.send("agent:event", message);
  }
}

function sendUpdaterStatus(status) {
  shellTelemetry.onUpdaterStatus(status);
  if (mainWindow && !mainWindow.isDestroyed()) {
    mainWindow.webContents.send("updater:status", status);
  }
}

// The core runs in the flectend daemon; this app is one of its clients.
const remote = remoteBridge({
  ipcMain, isTrusted: isTrustedIpcSender,
  record: () => bridge.record(),
  handoff: (enabled) => bridge.handoff(enabled),
  appImage: process.platform === "linux" && process.env.APPIMAGE && app.isPackaged
    ? { profile: app.getPath("userData"), version: app.getVersion(), resources: process.resourcesPath }
    : null,
  restart: () => bridge.restart(),
  whenIdle: (retry) => bridge.whenIdle(retry),
  window: () => mainWindow,
});
// Set after the bridge: a click opens the chat in the workspace it belongs to.
const notify = notifications({
  Notification,
  open: (sessionId, place) => {
    focusWindow(mainWindow);
    if (!place) sendToRenderer({ type: "session.open", id: sessionId });
    else if (place.location) switchRemoteProject(place.location, place.cwd, false, sessionId);
    else switchProject(place.cwd, sessionId);
  },
});
ipcMain.handle("flecten:notify", (event, input) => {
  if (!isTrustedIpcSender(event)) throw new Error("Untrusted window");
  notify(input ?? {});
});
const bridge = createAgentBridge({
  notify,
  onDaemon: remote.connect,
  profile: app.getPath("userData"),
  launch: (args) => {
    const launch = resolveAgentLaunch({
      repoRoot,
      resourcesPath: process.resourcesPath,
      explicitBin: productEnv("AGENT_BIN"),
      args,
    });
    if (smoke) smokeAgent = bundledAgent(launch.executable, process.resourcesPath, app.isPackaged);
    return launch;
  },
  env: () => ({ ...process.env, ...shellTelemetry.env(), FLECTEN_PROFILE: app.getPath("userData"), BUN_FEATURE_FLAG_NO_ORPHANS: "1" }),
  workspace: () => {
    if (agentLocation !== null) return { cwd: agentCwd, projectless: agentProjectless, location: agentLocation };
    if (!existsSync(agentCwd)) agentCwd = selection.select(null);
    return { cwd: agentCwd, projectless: selection.projectless, location: null };
  },
  message: (message) => {
    if (message.type === "error" && message.code === "protocol" && !message.sessionId && !message.clientId) {
      shellTelemetry.onShellError("agent_invalid_json");
      return;
    }
    sendToRenderer(message);
    if (message.type === "error" && (message.code === "project_locked" || message.code === "startup_failed")) {
      shellTelemetry.onShellError(message.code);
    }
    if (message.type === "agent.exit") shellTelemetry.onAgentExit(message.code ?? null, message.signal ?? null);
    if (message.type === "status") {
      lastStatus = message;
      shellTelemetry.onStatus(message);
      updateRuntime?.applyStatus(message);
      sessionLinks.status();
      if (pendingSession) { const id = pendingSession; pendingSession = null; sendToRenderer({ type: "session.open", id }); }
    }
  },
  invalid: () => shellTelemetry.onShellError("agent_invalid_json"),
  lost: (reason, restarting) => {
    if (!restarting) shellTelemetry.onAgentExit(null, "core_lost");
    sendToRenderer({ type: "agent.exit", code: null, message: reason, restarting });
  },
  log: (line) => console.error(`[agent] ${line}`),
});

function sendToAgent(command) {
  bridge.send(command);
}

function createWindow() {
  // Tests and screenshots start at the reference size; people get the window they left.
  const boundsFile = join(app.getPath("userData"), "window-state.json");
  const bounds = automated
    ? { ...DEFAULT_BOUNDS, maximized: false }
    : restoredBounds(boundsFile, screen.getAllDisplays());
  const { maximized, ...placement } = bounds;
  const win = new BrowserWindow({
    ...placement,
    minWidth: MIN_SIZE.width,
    minHeight: MIN_SIZE.height,
    show: false,
    frame: false,
    skipTaskbar: headless,
    backgroundColor: "#171717",
    title: "Flecten",
    paintWhenInitiallyHidden: true,
    webPreferences: {
      preload: join(shellDir, "preload.cjs"),
      contextIsolation: true,
      nodeIntegration: false,
      sandbox: true,
      ...(headless ? { backgroundThrottling: false } : {}),
    },
  });

  mainWindow = win;
  remote.presence(win);
  if (smoke) win.webContents.once("did-finish-load", () => {
    console.error("[smoke] did-finish-load");
    void smokeRenderer(win).then(finishSmoke).catch((error) => {
      console.error(`[smoke] ${error instanceof Error ? error.message : String(error)}`);
      app.exit(1);
    });
  });
  registerCloseConfirmation(win, trackedDialog, () => interfaceLocale);
  const trustedMedia = (contents, details) =>
    contents === win.webContents && details.isMainFrame &&
    isTrustedSenderUrl(details.requestingUrl ?? contents.getURL(), devOrigin);
  // A widget may write to the clipboard only when its frame was given `allow="clipboard-write"`.
  const widgetCopy = (permission, details) =>
    permission === "clipboard-sanitized-write" && (details.requestingUrl ?? "").startsWith("flecten-app://");
  win.webContents.session.setPermissionCheckHandler((contents, permission, _origin, details) =>
    widgetCopy(permission, details) ||
    (trustedMedia(contents, details) &&
    ((permission === "media" && details.mediaType === "audio") || permission === "clipboard-sanitized-write")),
  );
  win.webContents.session.setPermissionRequestHandler((contents, permission, callback, details) => {
    const audioOnly = details.mediaTypes?.length === 1 && details.mediaTypes[0] === "audio";
    callback(widgetCopy(permission, details) || (trustedMedia(contents, details) &&
      ((permission === "media" && audioOnly) || permission === "clipboard-sanitized-write")));
  });
  if (!automated) rememberBounds(win, boundsFile);
  win.once("ready-to-show", () => {
    if (!headless) {
      if (maximized) win.maximize();
      win.show();
      return;
    }
    win.showInactive();
    win.minimize();
  });
  win.on("closed", () => {
    if (mainWindow === win) mainWindow = null;
  });
  shellTelemetry.attachWindow(win);
  win.webContents.setWindowOpenHandler(() => ({ action: "deny" }));
  win.webContents.on("context-menu", (_event, params) => {
    const template = [];
    if (params.isEditable) {
      template.push(
        { role: "cut", enabled: params.editFlags.canCut },
        { role: "copy", enabled: params.editFlags.canCopy },
        { role: "paste", enabled: params.editFlags.canPaste },
        { type: "separator" },
        { role: "selectAll", enabled: params.editFlags.canSelectAll },
      );
    } else if (params.selectionText.trim().length > 0) {
      template.push({ role: "copy" });
    }
    if (template.length === 0) return;
    Menu.buildFromTemplate(template).popup({ window: win });
  });
  win.webContents.on("will-navigate", (event, url) => {
    let allowed = false;
    try {
      const target = new URL(url);
      allowed = devOrigin
        ? target.origin === devOrigin
        : target.protocol === "flecten:" && target.host === "app";
    } catch {
      allowed = false;
    }
    if (!allowed) event.preventDefault();
  });
  // A widget never navigates its frame: an address it builds could carry data past its CSP.
  win.webContents.on("will-frame-navigate", (event) => {
    if ((event.frame?.url ?? "").startsWith("flecten-app://")) event.preventDefault();
  });

  const loadMainWindow = (target) => {
    target.loadURL(devUrl || "flecten://app/index.html");
  };
  registerWindowRecovery({ app, win, dialog: trackedDialog, loadWindow: loadMainWindow, automated });
  loadMainWindow(win);
  if (devUrl && productEnv("DEVTOOLS") === "1") {
    win.webContents.openDevTools({ mode: "detach" });
  }

  if (screenshotPath) captureWhenLoaded(win, screenshotPath, () => app.quit());

  return win;
}

const files = computerFiles({
  record: () => bridge.record(),
  workspace: () => ({ cwd: agentCwd, location: agentLocation, id: bridge.workspaceId() }),
});

registerAttachmentIpc({
  BrowserWindow,
  clipboard,
  dialog: trackedDialog,
  ipcMain,
  isTrusted: isTrustedIpcSender,
  files,
});

registerSecretClipboard({ app, clipboard, ipcMain, isTrusted: isTrustedIpcSender });

// The window may not read the clipboard, so Chromium itself pastes into the focused field.
ipcMain.handle("flecten:paste", (event) => {
  if (isTrustedIpcSender(event)) event.sender.paste();
});

// /search in the composer: Chromium find-in-page highlights matches; an empty query clears them.
ipcMain.handle("flecten:open-external", async (event, value) => {
  if (!isTrustedIpcSender(event) || typeof value !== "string" || value.length > 8192) throw new Error("invalid external URL");
  const url = new URL(value);
  if ((url.protocol !== "http:" && url.protocol !== "https:") || url.username || url.password) throw new Error("external URL must use http or https without credentials");
  await shell.openExternal(url.href);
});

ipcMain.handle("flecten:find-in-page", (event, text) => {
  if (!isTrustedIpcSender(event)) return 0;
  const contents = event.sender;
  if (typeof text !== "string" || text.length === 0) {
    contents.stopFindInPage("clearSelection");
    return 0;
  }
  return new Promise((resolve) => {
    const done = (matches) => {
      clearTimeout(timer);
      contents.removeListener("found-in-page", onFound);
      resolve(matches);
    };
    const onFound = (_event, result) => {
      if (result.finalUpdate) done(result.matches ?? 0);
    };
    const timer = setTimeout(() => done(0), 2000);
    contents.on("found-in-page", onFound);
    contents.findInPage(text.slice(0, 500));
  });
});

registerProjectIpc({ ipcMain, dialog: trackedDialog, BrowserWindow, shell, isTrusted: isTrustedIpcSender, selection, switchProject,
  switchRemoteProject, location: () => agentLocation,
  refresh: () => sendToRenderer({ type: "projects.changed" }) });

registerLocaleIpc(ipcMain, isTrustedIpcSender, (locale) => { interfaceLocale = locale; });
ipcMain.on("window:control", (event, action) => {
  if (!isTrustedIpcSender(event) || !windowActions.has(action)) return;
  const win = BrowserWindow.fromWebContents(event.sender);
  if (!win) return;

  if (action === "minimize") win.minimize();
  if (action === "maximize") {
    if (win.isMaximized()) win.unmaximize();
    else win.maximize();
  }
  if (action === "close") win.close();
});

ipcMain.handle("flecten:restart-host", (event) => {
  if (!isTrustedIpcSender(event)) return "failed";
  return bridge.restart();
});

ipcMain.on("agent:command", (event, command) => {
  if (!isTrustedIpcSender(event)) return;
  const issue = validateAgentCommand(command, commandTypes);
  if (issue !== "") {
    shellTelemetry.onShellError("ipc_validation_failed");
    const requestId = typeof command?.requestId === "string" ? command.requestId : undefined;
    sendToRenderer(
      requestId
        ? { type: "response", requestId, ok: false, error: issue }
        : { type: "error", code: "invalid_input", message: issue },
    );
    return;
  }
  sendToAgent(command);
  if (command.type === "hello") sessionLinks.listening();
});

// Connect to the core immediately so it boots in parallel with Electron's Chromium initialization.
if (primary) bridge.start();

app.whenReady().then(async () => {
  if (!primary) return;
  protocol.handle("flecten", handleProtocol);
  protocol.handle("flecten-summary", (request) => handleSummaryProtocol(request, shellDir));
  protocol.handle("flecten-media", files.media);
  protocol.handle("flecten-app", (request) => handleMcpAppProtocol(request));
  protocol.handle("liquid", preferenceMigrationDocument);
  await migrateRendererPreferences(WebContentsView, app.getPath("userData")).catch((error) => {
    console.error("[profile] Could not migrate renderer preferences:", error);
  });
  Menu.setApplicationMenu(null);
  bridge.start();
  createWindow();
  app.on("window-all-closed", () => { if (process.platform !== "darwin") app.quit(); });
  updateRuntime = installUpdateRuntime({
    ipcMain, isTrusted: isTrustedIpcSender, emit: sendUpdaterStatus, automated, packaged: app.isPackaged,
  });
  if (lastStatus) updateRuntime.applyStatus(lastStatus);
  if (smoke) {
    console.error(`[smoke] ready (${process.platform}/${process.arch})`);
    const smokeTimeoutMs = process.platform === "darwin" && process.arch === "x64" ? 210_000 : 35_000;
    setTimeout(() => {
      if (smokeDone) return;
      console.error("[smoke] timed out waiting for packaged renderer readiness");
      app.exit(1);
    }, smokeTimeoutMs);
  }
  app.on("activate", () => { if (BrowserWindow.getAllWindows().length === 0) createWindow(); });
});

registerQuitLifecycle({
  app,
  hasAgent: () => bridge.active(),
  stopAgent: () => { remote.stop(); return bridge.shutdown(); },
  cleanupTempDirs: cleanupAttachmentTempDirs,
  disposeUpdater: () => {
    updateRuntime?.dispose();
    updateRuntime = null;
  },
});
