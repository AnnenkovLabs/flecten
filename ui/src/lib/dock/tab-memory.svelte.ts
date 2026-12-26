import { readPreference } from "../preference-storage";

export const WORKSPACE_DOCK_KEY = "flecten.workspace-dock";
const KEEP_KEY = "flecten.keep-tabs";

/** The rows of all projects change their place together, and nothing older stays behind. */
function move(from: Storage, to: Storage): void {
  const rows = (storage: Storage) =>
    Array.from({ length: storage.length }, (_, at) => storage.key(at) ?? "").filter((key) =>
      key.startsWith(WORKSPACE_DOCK_KEY),
    );
  for (const key of rows(to)) to.removeItem(key);
  for (const key of rows(from)) {
    to.setItem(key, from.getItem(key) ?? "");
    from.removeItem(key);
  }
}

/** Where the open tabs are remembered: until the app closes, or also after it. */
class TabMemory {
  keep = $state(readPreference(KEEP_KEY, "") === "true");

  setKeep(keep: boolean): void {
    if (keep === this.keep) return;
    this.keep = keep;
    try {
      localStorage.setItem(KEEP_KEY, String(keep));
      if (keep) move(sessionStorage, localStorage);
      else move(localStorage, sessionStorage);
    } catch {
      /* Optional preference storage. */
    }
  }

  read(key: string): string | null {
    try {
      return (this.keep ? localStorage : sessionStorage).getItem(key);
    } catch {
      return null;
    }
  }

  write(key: string, row: string): void {
    try {
      (this.keep ? localStorage : sessionStorage).setItem(key, row);
    } catch {
      /* Optional preference storage. */
    }
  }
}

export const tabMemory = new TabMemory();
