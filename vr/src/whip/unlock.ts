/** What has been found and whether the whip is earned, remembered on this headset. */
const KEY = "flecten.whip";

export interface Unlock {
  readonly owned: boolean;
  readonly found: number;
  /** A secret was triggered. "secret" for a new one, "owned" when it was the last. */
  find(id: string): "secret" | "owned" | undefined;
  /** The cheat. False when it was already earned. */
  earn(): boolean;
}

type Store = Pick<Storage, "getItem" | "setItem">;

function read(store: Store, secrets: readonly string[]): { found: Set<string>; owned: boolean } {
  try {
    const saved: unknown = JSON.parse(store.getItem(KEY) ?? "null");
    if (
      typeof saved === "object" &&
      saved !== null &&
      "found" in saved &&
      "owned" in saved &&
      Array.isArray(saved.found)
    ) {
      return {
        found: new Set(
          saved.found.filter((id): id is string => typeof id === "string" && secrets.includes(id)),
        ),
        owned: saved.owned === true,
      };
    }
  } catch {
    // Unreadable or blocked storage starts from nothing.
  }
  return { found: new Set(), owned: false };
}

export function createUnlock(secrets: readonly string[], store: Store = localStorage): Unlock {
  const state = read(store, secrets);
  const save = (): void => {
    try {
      store.setItem(KEY, JSON.stringify({ found: [...state.found], owned: state.owned }));
    } catch {
      // Full or blocked: it stays earned until the page closes.
    }
  };
  return {
    get owned() {
      return state.owned;
    },
    get found() {
      return state.found.size;
    },
    find(id) {
      if (!secrets.includes(id) || state.found.has(id)) return undefined;
      state.found.add(id);
      const last = !state.owned && state.found.size === new Set(secrets).size;
      if (last) state.owned = true;
      save();
      return last ? "owned" : "secret";
    },
    earn() {
      if (state.owned) return false;
      state.owned = true;
      save();
      return true;
    },
  };
}
