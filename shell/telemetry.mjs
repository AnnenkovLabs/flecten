const MAX_PENDING = 32;

const UPDATER_ERROR_CODES = {
  signature: ["ERR_UPDATER_INVALID_SIGNATURE"],
  checksum: ["ERR_CHECKSUM_MISMATCH", "ERR_UPDATER_NO_CHECKSUM"],
  manifest: [
    "ERR_UPDATER_ASSET_NOT_FOUND",
    "ERR_UPDATER_BLOCKMAP_FILE_NOT_FOUND",
    "ERR_UPDATER_CHANNEL_FILE_NOT_FOUND",
    "ERR_UPDATER_INVALID_RELEASE_FEED",
    "ERR_UPDATER_INVALID_UPDATE_INFO",
    "ERR_UPDATER_LATEST_VERSION_NOT_FOUND",
    "ERR_UPDATER_NO_FILES_PROVIDED",
    "ERR_UPDATER_NO_PUBLISHED_VERSIONS",
    "ERR_UPDATER_RELEASE_NOT_FOUND",
    "ERR_UPDATER_ZIP_FILE_NOT_FOUND",
  ],
  network: [
    "ERR_UPDATER_INSECURE_URL",
    "AbortError",
    "TimeoutError",
    "ABORT_ERR",
    "ECONNABORTED",
    "ECONNREFUSED",
    "ECONNRESET",
    "EHOSTUNREACH",
    "ENETUNREACH",
    "ENOTFOUND",
    "EAI_AGAIN",
    "EPIPE",
    "ETIMEDOUT",
    "CERT_HAS_EXPIRED",
    "DEPTH_ZERO_SELF_SIGNED_CERT",
    "SELF_SIGNED_CERT_IN_CHAIN",
    "UNABLE_TO_VERIFY_LEAF_SIGNATURE",
    "ERR_TLS_CERT_ALTNAME_INVALID",
  ],
};

export function classifyUpdaterError(code) {
  if (typeof code !== "string") return "unknown";
  // Two families named by their prefix: HTTP statuses and Chromium network errors.
  if (code.startsWith("HTTP_ERROR_") || code.startsWith("net::ERR_")) return "network";
  const found = Object.entries(UPDATER_ERROR_CODES).find(([, codes]) => codes.includes(code));
  return found ? found[0] : "unknown";
}

export function createShellTelemetry({ sendToAgent, packaged }) {
  const launchTs = Date.now();
  const pending = [];
  let ready = false;
  let channel = "beta";
  let lastUpdaterKey = "";
  let restartCount = 0;
  let nativeDialogsOpen = 0;

  function emit(event, properties) {
    const payload = { event, properties };
    if (ready) {
      sendToAgent({ type: "telemetry.track", ...payload });
      return;
    }
    if (pending.length >= MAX_PENDING) pending.shift();
    pending.push(payload);
  }

  function onRendererGone(reason, exitCode) {
    if (reason === "clean-exit") return;
    emit("app.crashed", {
      source: "renderer",
      error_name: String(reason || "gone").slice(0, 64),
      ...(typeof exitCode === "number" ? { exit_code: exitCode } : {}),
    });
  }

  function onShellError(kind, extra = {}) {
    emit("shell.error", { kind, ...extra });
  }

  return {
    env() {
      return {
        FLECTEN_LAUNCH_TS: String(launchTs),
        FLECTEN_PACKAGED: packaged ? "1" : "0",
      };
    },
    onStatus(message) {
      if (message?.update?.channel === "stable" || message?.update?.channel === "beta") {
        channel = message.update.channel;
      }
      ready = true;
      for (const item of pending.splice(0)) {
        sendToAgent({ type: "telemetry.track", ...item });
      }
    },
    onAgentExit(code, signal) {
      ready = false;
      if (code === 0 && !signal) return;
      restartCount += 1;
      emit("app.crashed", {
        source: "sidecar",
        restart_count: restartCount,
        ...(typeof code === "number" ? { exit_code: code } : {}),
        ...(typeof signal === "string" && signal.length > 0 ? { signal: signal.slice(0, 32) } : {}),
      });
    },
    onRendererGone,
    onShellError,
    attachWindow(win) {
      let frozenAt = 0;
      win.webContents.on("render-process-gone", (_event, details) =>
        onRendererGone(details.reason, details.exitCode),
      );
      win.webContents.on("did-fail-load", (_event, errorCode, _desc, _url, isMainFrame) => {
        if (isMainFrame) onShellError("renderer_load_failed", { error_code: errorCode });
      });
      win.on("unresponsive", () => {
        // Modal OS file/folder pickers block Chromium's hit-test ping on Windows/Linux.
        if (nativeDialogsOpen > 0) return;
        frozenAt = Date.now();
        onShellError("renderer_unresponsive");
      });
      win.on("responsive", () => {
        if (frozenAt === 0) return;
        const duration_ms = Math.max(0, Date.now() - frozenAt);
        frozenAt = 0;
        onShellError("renderer_responsive", { duration_ms });
      });
    },
    wrapDialog(dialog) {
      const wrapAsync = (method) => {
        if (typeof dialog?.[method] !== "function") return undefined;
        return async (...args) => {
          nativeDialogsOpen += 1;
          try {
            return await dialog[method](...args);
          } finally {
            nativeDialogsOpen = Math.max(0, nativeDialogsOpen - 1);
          }
        };
      };
      return {
        ...dialog,
        ...(wrapAsync("showOpenDialog") ? { showOpenDialog: wrapAsync("showOpenDialog") } : {}),
        ...(wrapAsync("showSaveDialog") ? { showSaveDialog: wrapAsync("showSaveDialog") } : {}),
        ...(wrapAsync("showMessageBox") ? { showMessageBox: wrapAsync("showMessageBox") } : {}),
        ...(typeof dialog?.showMessageBoxSync === "function"
          ? { showMessageBoxSync: (...args) => dialog.showMessageBoxSync(...args) }
          : {}),
      };
    },
    onUpdaterStatus(status) {
      if (!status || (status.state !== "available" && status.state !== "downloaded" && status.state !== "error")) {
        return;
      }
      const key = `${status.state}:${status.version ?? ""}:${channel}`;
      if (key === lastUpdaterKey) return;
      lastUpdaterKey = key;
      emit("updater.state", {
        state: status.state,
        channel,
        ...(typeof status.version === "string" && status.version.length > 0
          ? { target_version: status.version.slice(0, 32) }
          : {}),
        ...(status.state === "error" ? { error_kind: classifyUpdaterError(status.code) } : {}),
      });
    },
    onDeepLink() {
      emit("app.deep_link", { kind: "session" });
    },
  };
}
