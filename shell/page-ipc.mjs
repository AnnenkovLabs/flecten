/** What a page asks of the system and of its own window: links outside and find in page. */
export function registerPageIpc({ ipcMain, shell, isTrusted }) {
  ipcMain.handle("flecten:open-external", async (event, value) => {
    if (!isTrusted(event) || typeof value !== "string" || value.length > 8192) throw new Error("invalid external URL");
    const url = new URL(value);
    // A mail or phone address goes to the program the system has for it.
    if (!["http:", "https:", "mailto:", "tel:"].includes(url.protocol) || url.username || url.password) throw new Error("external URL must use http, https, mailto or tel without credentials");
    await shell.openExternal(url.href);
  });

  // /search in the composer: Chromium highlights the matches; an empty query clears them.
  ipcMain.handle("flecten:find-in-page", (event, text) => {
    if (!isTrusted(event)) return 0;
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
}
