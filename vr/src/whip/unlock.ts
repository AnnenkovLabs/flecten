/** What has been found and in which projects the whip is earned, remembered on this headset. */
const KEY = "flecten.whip";

export interface Unlock {
  /** In the project that is open now. */
  readonly owned: boolean;
  readonly found: number;
  /** A secret was triggered. "secret" for a new one, "owned" when it was the last. */
  find(id: string): "secret" | "owned" | undefined;
  /** Earned in the open project. False when it was already. */
  earn(): boolean;
}

type Store = Pick<Storage, "getItem" | "setItem">;

function read(
  store: Store,
  secrets: readonly string[],
): { found: Set<string>; projects: Set<string> } {
  try {
    const saved: unknown = JSON.parse(store.getItem(KEY) ?? "null");
    if (
      typeof saved === "object" &&
      saved !== null &&
      "found" in saved &&
      "projects" in saved &&
      Array.isArray(saved.found) &&
      Array.isArray(saved.projects)
    ) {
      return {
        found: new Set(
          saved.found.filter((id): id is string => typeof id === "string" && secrets.includes(id)),
        ),
        projects: new Set(
          saved.projects.filter((path): path is string => typeof path === "string"),
        ),
      };
    }
  } catch {
    // Unreadable or blocked storage starts from nothing.
  }
  return { found: new Set(), projects: new Set() };
}

export function createUnlock(
  secrets: readonly string[],
  project: () => string,
  store: Store = localStorage,
): Unlock {
  const state = read(store, secrets);
  const save = (): void => {
    try {
      store.setItem(
        KEY,
        JSON.stringify({ found: [...state.found], projects: [...state.projects] }),
      );
    } catch {
      // Full or blocked: it stays earned until the page closes.
    }
  };
  return {
    get owned() {
      return state.projects.has(project());
    },
    get found() {
      return state.found.size;
    },
    find(id) {
      if (!secrets.includes(id) || state.found.has(id)) return undefined;
      state.found.add(id);
      const last = !state.projects.has(project()) && state.found.size === new Set(secrets).size;
      if (last) state.projects.add(project());
      save();
      return last ? "owned" : "secret";
    },
    earn() {
      if (state.projects.has(project())) return false;
      state.projects.add(project());
      save();
      return true;
    },
  };
}
