import type { ElectronApplication } from "@playwright/test";
import type { BrowserLibraryCommand } from "../../shared/browser-library";

/** The runtime's `browser.library` and `browser` commands, answered at the window's IPC. */

export interface LibraryFake {
  locked: boolean;
  sent: BrowserLibraryCommand[];
}
type Host = typeof globalThis & { libraryFake: LibraryFake };

export async function fakeLibrary(app: ElectronApplication): Promise<void> {
  await app.evaluate(({ ipcMain }) => {
    const fake: LibraryFake = { locked: false, sent: [] };
    (globalThis as Host).libraryFake = fake;
    const now = Date.now();
    const login = (id: string, title: string, username: string, over: object = {}) => ({
      id,
      title,
      sites: [`${title.toLowerCase().replaceAll(" ", "")}.com`],
      username,
      hasPassword: true,
      hasCode: false,
      hasNotes: false,
      hasPrevious: false,
      passkeys: 0,
      use: "ask",
      weak: false,
      reused: false,
      createdAt: now,
      changedAt: now,
      ...over,
    });
    const logins = [
      login("1", "GitHub", "octocat@example.com", {
        hasCode: true,
        hasNotes: true,
        hasPrevious: true,
        passkeys: 1,
        use: "always",
      }),
      login("2", "Google", "anna.kovalenko@example.com", { hasNotes: true, hasPrevious: true }),
      login("3", "Old Forum", "anna", { weak: true }),
      login("4", "Figma", "anna@studio.example", { reused: true }),
      login("5", "Linear", "anna@studio.example", { reused: true }),
      ...["Notion", "Slack", "Vercel", "Cloudflare", "Stripe", "Spotify"].map((name, at) =>
        login(`n${at}`, name, "anna@studio.example"),
      ),
    ];
    const build = (mode: string, over: object = {}) => ({
      mode,
      source: mode === "browse" ? "firefox-add-ons" : "chrome-web-store",
      match: "original",
      from: `${mode}-address`,
      version: "1.62.0",
      pending: false,
      permissions: [{ id: "sites" }, { id: "declarativeNetRequest" }],
      hasPopup: true,
      hasOptions: true,
      ...over,
    });
    let extensions = [
      {
        id: "ublock",
        name: "uBlock Origin",
        description: "An efficient blocker for ads and trackers.",
        enabled: true,
        builds: [build("browse"), build("devtools", { pending: true })],
      },
      {
        id: "json",
        name: "JSON Viewer",
        description: "Shows JSON responses as a tree.",
        enabled: false,
        builds: [
          build("devtools", {
            version: "0.18",
            addedPermissions: [{ id: "bookmarks" }],
          }),
        ],
      },
    ];
    let contacts = [
      {
        id: "home",
        label: "Home",
        fields: { name: "Anna Kovalenko", email: "anna@example.com", tel: "+380 67 000 00 00" },
        emails: [],
        phones: [],
      },
      {
        id: "work",
        label: "Work",
        fields: { "given-name": "Anna", email: "anna@studio.example" },
        emails: ["billing@studio.example"],
        phones: [],
      },
    ];
    const titles = [
      ["https://github.com/AnnenkovLabs/flecten/pulls", "Pull requests", "agent"],
      ["https://developer.mozilla.org/en-US/docs/Web/API/Clipboard", "Clipboard API", "agent"],
      ["https://news.ycombinator.com/", "Hacker News", "person"],
      ["https://www.figma.com/files/recent", "Recents", "person"],
      ["https://docs.stripe.com/testing", "Test your integration", "agent"],
    ];
    let visits = titles.map(([url, title, by], at) => ({
      id: `v${at}`,
      at: now - at * 7 * 3_600_000,
      url,
      title,
      by,
      sessionId: "s",
    }));
    let privacy = { hideUsernames: true, hideEmails: false, hideContacts: true, historyDays: 90 };
    let password = false;
    let minutes = 0;

    let profiles = [{ id: "main", name: "", sites: 14 }];

    const answer = (command: BrowserLibraryCommand): object => {
      const vault = {
        key: password ? "password" : "keychain",
        locked: fake.locked,
        lockAfterMinutes: minutes,
      };
      switch (command.action) {
        case "vault.state":
          return { vault };
        case "vault.unlock":
          if (command.password !== "open sesame")
            throw new Error("That password does not open it.");
          fake.locked = false;
          return { vault: { ...vault, locked: false } };
        case "vault.lock":
          fake.locked = true;
          return { vault: { ...vault, locked: true } };
        case "vault.password":
          password = Boolean(command.next);
          minutes = command.lockAfterMinutes;
          return { vault };
        case "logins.list":
          return { logins };
        case "logins.save":
          return { login: logins[0] };
        case "logins.reveal": {
          if (command.what === "code")
            return {
              secret: {
                value: "492817",
                until: (Math.floor(Date.now() / 30_000) + 1) * 30_000,
                period: 30,
              },
            };
          const values = {
            password: "tq8-Vb!mR2-xKf9",
            notes: "Recovery codes are in the safe.",
            previous: "old-password-1\nold-password-2",
          };
          return { secret: { value: values[command.what] } };
        }
        case "logins.generate":
          return { secret: { value: "harbor-violet-ember-quartz-42!" } };
        case "profiles.list":
          return { profiles };
        case "profiles.save":
          if (command.name.toLowerCase() === "main") throw new Error("That name is taken.");
          profiles = [...profiles, { id: "work", name: command.name, sites: 0 }];
          return { profiles };
        case "profiles.delete":
          profiles = profiles.filter((profile) => profile.id !== command.id);
          return { profiles };
        case "contacts.list":
          return { contacts };
        case "contacts.delete":
          contacts = contacts.filter((contact) => contact.id !== command.id);
          return { contacts };
        case "privacy.get":
          return { privacy };
        case "privacy.save":
          privacy = command.privacy as typeof privacy;
          return { privacy };
        case "extensions.list":
          return { extensions };
        case "extensions.inspect":
          if (command.from === "devtools-address")
            return {
              offer: {
                extension: {
                  id: "json",
                  name: "JSON Viewer",
                  description: "Shows JSON responses as a tree.",
                  enabled: true,
                  builds: [build("devtools"), build("browse")],
                },
                candidates: [],
                adaptable: false,
              },
            };
          return {
            offer: {
              extension: {
                id: "new",
                name: "Dark Reader",
                description: "A dark theme for every website.",
                enabled: true,
                builds: [build("devtools", { version: "4.9.99" })],
              },
              candidates: [
                { from: "a", name: "Dark Reader", author: "Alexander Shutau", users: 1_200_000 },
                { from: "b", name: "Dark Mode for Web", author: "another author", users: 3_400 },
              ],
              adaptable: true,
            },
          };
        case "extensions.pair":
          return {
            extension: extensions.find((extension) => extension.id === command.id),
            failedBuild: { mode: "browse", reason: "The store did not answer." },
          };
        case "extensions.enable":
          extensions = extensions.map((extension) =>
            extension.id === command.id ? { ...extension, enabled: command.enabled } : extension,
          );
          return { extension: extensions.find((extension) => extension.id === command.id) };
        case "history.list": {
          const find = (command.find ?? "").toLowerCase();
          return { visits: visits.filter((visit) => visit.title?.toLowerCase().includes(find)) };
        }
        case "history.delete":
          visits = visits.filter((visit) => !command.ids.includes(visit.id));
          return {};
        default:
          return {};
      }
    };

    const core = ipcMain.listeners("agent:command");
    ipcMain.removeAllListeners("agent:command");
    ipcMain.on("agent:command", (event, command) => {
      // Nothing of the browser reaches the real runtime, so no vault or profile is ever opened.
      if (command?.type !== "browser" && command?.type !== "browser.library") {
        for (const listener of core) listener(event, command);
        return;
      }
      if (!command.requestId) return;
      const reply = (body: object) =>
        event.sender.send("agent:event", {
          type: "response",
          requestId: command.requestId,
          ...body,
        });
      if (command.type === "browser") return reply({ ok: true, browser: { sites: [] } });
      fake.sent.push(command);
      try {
        reply({ ok: true, library: answer(command) });
      } catch (error) {
        reply({ ok: false, error: (error as Error).message });
      }
    });
  });
}

export const sentCommands = (app: ElectronApplication): Promise<BrowserLibraryCommand[]> =>
  app.evaluate(() => (globalThis as Host).libraryFake.sent);
