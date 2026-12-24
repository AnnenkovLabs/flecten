import { type Placeholder, placeholders } from "../../../shared/browser-placeholders";
import { ask } from "./browser-library/api";

/** The person's own usernames, emails and contacts, to show where an answer names them. */
export const ownData = $state<{ entries: Placeholder[] }>({ entries: [] });

let loadedAt = 0;

export async function loadOwnData(): Promise<void> {
  if (Date.now() - loadedAt < 5_000) return;
  loadedAt = Date.now();
  try {
    const [logins, contacts] = await Promise.all([
      ask("logins", { action: "logins.list" }),
      ask("contacts", { action: "contacts.list" }),
    ]);
    ownData.entries = placeholders(logins, contacts);
  } catch {
    // A locked vault or a runtime without the browser: the placeholders stay as written.
  }
}
