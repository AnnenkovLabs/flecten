import type { ElectronApplication, Page } from "@playwright/test";
import type { BrowserCommand, BrowserLogEntry, BrowserState } from "../../shared/browser";

/** A runtime faked at the window's IPC: states, pictures and replies of the `browser` command. */
export const VIEWPORT = { width: 1280, height: 800 };

export interface Fake {
  state: BrowserState | null;
  offer: boolean;
  /** The still picture a pause answers with. */
  still: string;
  sent: BrowserCommand[];
  console: BrowserLogEntry[];
  network: BrowserLogEntry[];
}
export type Host = typeof globalThis & { fakeBrowser: Fake };

function logs(): Pick<Fake, "console" | "network"> {
  const at = Date.now();
  return {
    console: [
      { id: 1, at, kind: "navigation", text: "https://shop.example/cart" },
      { id: 2, at, kind: "info", text: "[vite] connected." },
      { id: 3, at, kind: "warning", text: "Image shop-hero.png has no explicit width and height." },
      {
        id: 4,
        at,
        kind: "error",
        text: "TypeError: Cannot read properties of undefined (reading 'total') at CartSummary.svelte:41:18",
      },
      { id: 5, at, kind: "log", text: "cart items 3" },
    ],
    network: [
      { id: 1, at, kind: "navigation", text: "https://shop.example/cart" },
      {
        id: 2,
        at,
        kind: "document",
        method: "GET",
        text: "https://shop.example/cart",
        status: 200,
        ms: 84,
        bytes: 14_200,
      },
      {
        id: 3,
        at,
        kind: "script",
        method: "GET",
        text: "https://shop.example/assets/index-4f1c.js",
        status: 200,
        ms: 121,
        bytes: 418_000,
      },
      {
        id: 4,
        at,
        kind: "fetch",
        method: "POST",
        text: "https://api.shop.example/v1/cart/price?currency=EUR&coupon=WINTER",
        status: 500,
        ms: 1204,
        bytes: 312,
      },
      {
        id: 5,
        at,
        kind: "image",
        method: "GET",
        text: "https://cdn.shop.example/hero.webp",
        failed: true,
      },
    ],
  };
}

export async function fakeRuntime(app: ElectronApplication): Promise<void> {
  await app.evaluate(({ ipcMain }, seed) => {
    const fake: Fake = { state: null, offer: false, still: "", sent: [], ...seed };
    (globalThis as Host).fakeBrowser = fake;
    const sites = Array.from({ length: 3000 }, (_, i) => ({
      site:
        ["github.com", "google.com", "figma.com", "linear.app", "notion.so"][i] ??
        `site-${i}.example`,
      cookies: (i % 7) + 1,
      passwords: i % 3 === 0 ? 1 : 0,
    }));
    const sources = [
      {
        id: "chrome:Default",
        browser: "Google Chrome",
        profile: "Oleksandra",
        cookies: "ready",
        passwords: "ready",
      },
      {
        id: "firefox:main",
        browser: "Firefox",
        profile: "default-release",
        cookies: "ready",
        passwords: "ready",
      },
      {
        id: "safari:main",
        browser: "Safari",
        profile: "Personal",
        cookies: "blocked",
        passwords: "blocked",
      },
    ];
    const profiles = [
      { id: "main", name: "", sites: 12 },
      { id: "work", name: "Work", sites: 3 },
    ];
    const core = ipcMain.listeners("agent:command");
    ipcMain.removeAllListeners("agent:command");
    ipcMain.on("agent:command", (event, command) => {
      const answer = (field: string, value: object) =>
        event.sender.send("agent:event", {
          type: "response",
          requestId: command.requestId,
          ok: true,
          [field]: value,
        });
      const change = (patch: Partial<BrowserState>) => {
        if (!fake.state) return;
        fake.state = { ...fake.state, ...patch };
        event.sender.send("agent:event", {
          type: "browser.event",
          event: { kind: "state", state: fake.state },
        });
      };
      if (command?.type === "browser.library" && command.action === "profiles.list")
        return void answer("library", { profiles });
      if (command?.type !== "browser") {
        for (const listener of core) listener(event, command);
        return;
      }
      fake.sent.push(command);
      let reply: object = {};
      if (command.action === "state") reply = { state: fake.state, offerImport: fake.offer };
      if (command.action === "logins.sources") reply = { sources };
      if (command.action === "logins.sites") reply = { sites };
      if (command.action === "logins.list") reply = { sites: sites.slice(0, 3) };
      if (command.action === "logs") {
        const list = command.source === "console" ? fake.console : fake.network;
        reply = { logs: list.filter((entry) => entry.id > command.after) };
      }
      if (command.action === "control" && fake.state) {
        const person = command.holder === "person";
        if (!person) delete fake.state.handoff;
        change({ control: command.holder, agentWaits: person });
      }
      if (command.action === "pause") {
        change({ control: "paused" });
        reply = { picture: fake.still, state: fake.state };
      }
      if (command.action === "resume") {
        const waits = fake.state?.agentWaits;
        change({ control: "agent", agentWaits: false });
        const marked = command.drawing && !waits ? { marked: "box: button e12 Sign in" } : {};
        reply = { ...marked, state: fake.state };
      }
      if (command.action === "passkey" && fake.state) {
        delete fake.state.passkey;
        change({});
      }
      if (command.action === "saveLogin" && fake.state) {
        delete fake.state.offerSave;
        change({});
      }
      if (command.requestId) answer("browser", reply);
    });
  }, logs());
}

/** Events of the chat itself, as the runtime would send them. */
export async function chat(app: ElectronApplication, events: object[]): Promise<void> {
  await app.evaluate(({ BrowserWindow }, list) => {
    for (const event of list)
      BrowserWindow.getAllWindows()[0]?.webContents.send("agent:event", event);
  }, events);
}

export async function emit(app: ElectronApplication, event: object): Promise<void> {
  await app.evaluate(
    ({ BrowserWindow }, message) => {
      const fake = (globalThis as Host).fakeBrowser;
      if (message.kind === "state") fake.state = message.state as BrowserState;
      BrowserWindow.getAllWindows()[0]?.webContents.send("agent:event", {
        type: "browser.event",
        event: message,
      });
    },
    event as { kind: string; state?: unknown },
  );
}

export const sent = (app: ElectronApplication) =>
  app.evaluate(() => (globalThis as Host).fakeBrowser.sent);

/** A shop page drawn in the window itself, with its button where the agent's cursor goes. */
export async function picture(page: Page): Promise<string> {
  return page.evaluate(({ width, height }) => {
    const canvas = document.createElement("canvas");
    canvas.width = width;
    canvas.height = height;
    const draw = canvas.getContext("2d");
    if (!draw) throw new Error("No 2d context");
    const box = (color: string, x: number, y: number, w: number, h: number) => {
      draw.fillStyle = color;
      draw.fillRect(x, y, w, h);
    };
    const text = (value: string, x: number, y: number, size: number, color = "#1c1c1f") => {
      draw.fillStyle = color;
      draw.font = `${size}px sans-serif`;
      draw.fillText(value, x, y);
    };
    box("#ffffff", 0, 0, width, height);
    box("#f3f3f5", 0, 0, width, 72);
    text("Northwind Shop", 40, 46, 24);
    text("Sign in to continue to checkout", 420, 220, 30);
    for (const [index, label] of ["Email", "Password"].entries()) {
      text(label, 420, 280 + index * 92, 16, "#5b5b63");
      draw.strokeStyle = "#c9c9d1";
      draw.strokeRect(420, 292 + index * 92, 440, 46);
    }
    box("#1c1c1f", 420, 468, 440, 52);
    text("Sign in", 608, 501, 18, "#ffffff");
    return canvas.toDataURL("image/jpeg", 0.85).split(",")[1] ?? "";
  }, VIEWPORT);
}
