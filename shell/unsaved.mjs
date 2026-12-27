/**
 * Every way to another project goes through the shell's two switches, and both ask here: while the
 * window holds unsaved files it stays in its folder, where only a chat of that folder opens.
 */
export function unsavedGate({ ipcMain, isTrusted, blocked, openChat, sameFolder }) {
  /** The page that holds unsaved files; a window that is gone holds nothing. */
  let holder = null;
  ipcMain.on("window:unsaved", (event, value) => {
    if (isTrusted(event)) holder = value === true ? event.sender : null;
  });
  const holds = () => holder !== null && !holder.isDestroyed();
  return {
    holds,
    /** `true` when the window must not move to `path` on `location`. */
    stays(location, path, sessionId) {
      if (!holds()) return false;
      if (!sameFolder(location, path)) blocked();
      else if (sessionId) openChat(sessionId);
      return true;
    },
  };
}
