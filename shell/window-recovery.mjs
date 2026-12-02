export const MAX_AUTO_RELOADS = 2;
export const RELOAD_WINDOW_MS = 30_000;
const ERR_ABORTED = -3;

/**
 * Recovers a frameless window from renderer/GPU crashes or initial load failures
 * so the app never stays stuck hidden holding the single-instance lock.
 */
export function registerWindowRecovery({
  app,
  win,
  dialog,
  loadWindow,
  automated = false,
  now = () => Date.now(),
  log = (line) => console.error(line),
}) {
  const reloadTimestamps = [];
  let dialogOpen = false;

  function revealWindow() {
    if (win.isDestroyed()) return;
    if (!automated && !win.isVisible()) win.show();
    if (!automated) win.focus();
  }

  function showFallback(title, message) {
    if (automated) {
      log(`[shell] ${title}: ${message}`);
      app.exit(1);
      return;
    }
    if (dialogOpen || win.isDestroyed()) return;
    dialogOpen = true;
    revealWindow();
    void Promise.resolve(
      dialog.showMessageBox(win, {
        type: "error",
        title,
        message,
        buttons: ["Reload", "Quit"],
        defaultId: 0,
        cancelId: 1,
        noLink: true,
      }),
    )
      .then((result) => {
        dialogOpen = false;
        if (win.isDestroyed()) return;
        if (result?.response === 0) {
          reloadTimestamps.length = 0;
          loadWindow(win);
        } else {
          app.quit();
        }
      })
      .catch(() => {
        dialogOpen = false;
        app.quit();
      });
  }

  const onRenderProcessGone = (_event, details) => {
    const reason = details?.reason ?? "unknown";
    if (reason === "clean-exit" || win.isDestroyed()) return;
    log(`[shell] renderer process gone: ${reason} (exitCode=${details?.exitCode ?? "unknown"})`);
    revealWindow();
    const current = now();
    while (reloadTimestamps.length > 0 && current - reloadTimestamps[0] > RELOAD_WINDOW_MS) {
      reloadTimestamps.shift();
    }
    if (reloadTimestamps.length < MAX_AUTO_RELOADS) {
      reloadTimestamps.push(current);
      loadWindow(win);
      return;
    }
    showFallback(
      "Window stopped unexpectedly",
      `The Flecten window crashed (${reason}). Reload to continue or quit the app.`,
    );
  };

  const onDidFailLoad = (_event, errorCode, errorDescription, _validatedURL, isMainFrame) => {
    if (!isMainFrame || errorCode === ERR_ABORTED || win.isDestroyed()) return;
    log(`[shell] main frame failed to load: ${errorDescription || errorCode} (${errorCode})`);
    showFallback(
      "Could not load window",
      `Failed to load the interface (${errorDescription || String(errorCode)}). Reload to retry or quit the app.`,
    );
  };

  const onChildProcessGone = (_event, details) => {
    const reason = details?.reason ?? "unknown";
    if (reason === "clean-exit") return;
    log(
      `[shell] child process gone: type=${details?.type ?? "unknown"} reason=${reason} exitCode=${details?.exitCode ?? "unknown"}`,
    );
  };

  win.webContents.on("render-process-gone", onRenderProcessGone);
  win.webContents.on("did-fail-load", onDidFailLoad);
  app.on("child-process-gone", onChildProcessGone);

  const dispose = () => {
    app.removeListener("child-process-gone", onChildProcessGone);
    if (!win.isDestroyed()) {
      win.webContents.removeListener("render-process-gone", onRenderProcessGone);
      win.webContents.removeListener("did-fail-load", onDidFailLoad);
    }
  };
  win.on("closed", dispose);
  return dispose;
}

/**
 * Tears down sidecar, attachment temp dirs and updater only in `will-quit` (after all windows
 * confirmed close), so canceling close via `will-prevent-unload` keeps the app alive.
 */
export function registerQuitLifecycle({ app, hasAgent, stopAgent, cleanupTempDirs, disposeUpdater }) {
  let quitting = false;
  app.on("will-quit", (event) => {
    if (quitting) return;
    quitting = true;
    cleanupTempDirs();
    disposeUpdater();
    if (!hasAgent()) return;
    event.preventDefault();
    void stopAgent(true).finally(() => app.quit());
  });
}
