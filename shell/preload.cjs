const MAX_COMMAND_BYTES = 4 * 1024 * 1024;
const MAX_PROMPT_CHARS = 200_000;

function isHttpOrigin(value) {
  if (typeof value !== "string" || value.length === 0) return false;
  try {
    const parsed = new URL(value);
    return parsed.protocol === "http:" || parsed.protocol === "https:";
  } catch {
    return false;
  }
}

function isTrustedSenderUrl(url, devOrigin = null) {
  if (typeof url !== "string" || url.length === 0) return false;
  try {
    const target = new URL(url);
    if (target.protocol === "flecten:" && target.host === "app") return true;
    return isHttpOrigin(devOrigin) && target.origin === devOrigin;
  } catch {
    return false;
  }
}

function commandBytes(line) {
  if (typeof TextEncoder === "function") return new TextEncoder().encode(line).length;
  return line.length;
}

function validateAgentCommand(command, allowedTypes = null, maxBytes = MAX_COMMAND_BYTES) {
  if (!command || typeof command !== "object" || Array.isArray(command)) {
    return "command must be an object";
  }
  if (typeof command.type !== "string" || command.type.length === 0) {
    return "command type is required";
  }
  if (allowedTypes && !allowedTypes.has(command.type)) {
    return `unknown command: ${command.type}`;
  }
  if (command.requestId !== undefined && typeof command.requestId !== "string") {
    return "requestId must be a string";
  }
  if (
    command.prompt !== undefined &&
    (typeof command.prompt !== "string" || command.prompt.length > MAX_PROMPT_CHARS)
  ) {
    return "prompt is invalid or too long";
  }
  let line;
  try {
    line = JSON.stringify(command);
  } catch {
    return "command is not serializable";
  }
  if (typeof line !== "string") return "command is not serializable";
  if (commandBytes(line) > maxBytes) return "command is too large";
  return "";
}

const isRenderer = typeof process !== "undefined" && process.type === "renderer";

if (isRenderer) {
  const { contextBridge, ipcRenderer, webFrame, webUtils } = require("electron");

  contextBridge.exposeInMainWorld("desktop", {
    setLocale: (locale) => ipcRenderer.send("window:locale", locale),
    setUnsaved: (unsaved) => ipcRenderer.send("window:unsaved", unsaved === true),
    setInterfaceScale: (percentage) => {
      if (!Number.isInteger(percentage) || percentage < 75 || percentage > 125 || percentage % 5 !== 0) return;
      webFrame.setZoomFactor(percentage / 100);
    },
    control: (action) => ipcRenderer.send("window:control", action),
    chooseProject: () => ipcRenderer.invoke("flecten:choose-project"),
    pickModule: () => ipcRenderer.invoke("flecten:pick-module"),
    selectProject: (path, sessionId) => ipcRenderer.invoke("flecten:select-project", path, sessionId),
    selectServerProject: (path, sessionId) => ipcRenderer.invoke("flecten:select-server-project", path, sessionId),
    selectComputerProject: (location, path, projectless, sessionId) =>
      ipcRenderer.invoke("flecten:select-computer-project", location, path, projectless, sessionId),
    removeProject: (path) => ipcRenderer.invoke("flecten:remove-project", path),
    revealPath: (path) => ipcRenderer.invoke("flecten:reveal-path", path),
    openInEditor: (path, line) => ipcRenderer.invoke("flecten:open-in-editor", path, line),
    notify: (input) => ipcRenderer.invoke("flecten:notify", input),
    pickAttachments: () => ipcRenderer.invoke("flecten:pick-attachments"),
    pasteImage: () => ipcRenderer.invoke("flecten:paste-image"),
    describePaths: (paths) => ipcRenderer.invoke("flecten:describe-paths", paths),
    saveDropped: (name, bytes) => ipcRenderer.invoke("flecten:save-dropped", name, bytes),
    readImage: (path) => ipcRenderer.invoke("flecten:read-image", path),
    saveEditedImage: (dataUrl, baseName) =>
      ipcRenderer.invoke("flecten:save-edited-image", dataUrl, baseName),
    findInPage: (text) => ipcRenderer.invoke("flecten:find-in-page", text),
    openExternal: (url) => ipcRenderer.invoke("flecten:open-external", url),
    paste: () => ipcRenderer.invoke("flecten:paste"),
    copySecret: (text) => ipcRenderer.invoke("flecten:copy-secret", text),
    pathForFile: (file) => {
      try {
        return webUtils.getPathForFile(file);
      } catch {
        return "";
      }
    },
    remote: {
      state: () => ipcRenderer.invoke("remote:state"),
      change: (patch) => ipcRenderer.invoke("remote:change", patch),
      pair: () => ipcRenderer.invoke("remote:pair"),
      revoke: (deviceId) => ipcRenderer.invoke("remote:revoke", deviceId),
      testPush: () => ipcRenderer.invoke("remote:test-push"),
      onState: (listener) => {
        const handler = (_event, state) => listener(state);
        ipcRenderer.on("remote:state", handler);
        return () => ipcRenderer.removeListener("remote:state", handler);
      },
    },
    restartHost: () => ipcRenderer.invoke("flecten:restart-host"),
    agent: {
      send: (command) => {
        if (validateAgentCommand(command) !== "") return false;
        ipcRenderer.send("agent:command", command);
        return true;
      },
      onEvent: (listener) => {
        const handler = (_event, message) => listener(message);
        ipcRenderer.on("agent:event", handler);
        return () => ipcRenderer.removeListener("agent:event", handler);
      },
    },
    updater: {
      state: () => ipcRenderer.invoke("updater:state"),
      check: () => ipcRenderer.invoke("updater:check"),
      download: () => ipcRenderer.invoke("updater:download"),
      install: () => ipcRenderer.invoke("updater:install"),
      onStatus: (listener) => {
        const handler = (_event, status) => listener(status);
        ipcRenderer.on("updater:status", handler);
        return () => ipcRenderer.removeListener("updater:status", handler);
      },
    },
  });
}

module.exports = {
  isTrustedSenderUrl,
  validateAgentCommand,
  MAX_COMMAND_BYTES,
  MAX_PROMPT_CHARS,
};
