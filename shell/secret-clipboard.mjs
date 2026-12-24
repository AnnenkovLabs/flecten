/** How long a copied password or one-time code stays on the clipboard. */
export const SECRET_CLIPBOARD_MS = 60_000;

/**
 * The window may write the clipboard but not read it, so the main process takes a copied secret
 * back, and only while the clipboard still holds it.
 */
export function registerSecretClipboard({ app, clipboard, ipcMain, isTrusted }) {
  let held;
  let timer;

  const forget = () => {
    clearTimeout(timer);
    if (held !== undefined && clipboard.readText() === held) clipboard.clear();
    held = undefined;
  };

  ipcMain.handle("flecten:copy-secret", (event, text) => {
    if (!isTrusted(event) || typeof text !== "string" || !text || text.length > 20_000) return false;
    forget();
    clipboard.writeText(text);
    held = text;
    timer = setTimeout(forget, SECRET_CLIPBOARD_MS);
    return true;
  });
  app.on("will-quit", forget);
}
