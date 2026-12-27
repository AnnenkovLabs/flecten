import type { BrowserCommand, BrowserReply } from "../../shared/browser";
import { navigate } from "./calls";
import type { BrowserSession } from "./session";

/** What the person does with the page in the pane. */

const LOG_ENTRIES = 500;

const PAGE_ACTIONS = [
  "watch",
  "unwatch",
  "navigate",
  "tab",
  "input",
  "files",
  "control",
  "decline",
  "pause",
  "resume",
  "passkey",
  "saveLogin",
  "logs",
] as const;
/** The commands that act on an open browser; the core does the others itself. */
export type PageCommand = Extract<BrowserCommand, { action: (typeof PAGE_ACTIONS)[number] }>;

async function move(
  session: BrowserSession,
  command: Extract<BrowserCommand, { action: "navigate" }>,
): Promise<void> {
  const tab = await session.tab();
  if (command.to === "stop") {
    await tab.page.evaluate("window.stop()").catch(() => undefined);
    return;
  }
  if (command.to === "url" && !command.url) throw new Error("navigate needs a url.");
  const args = command.to === "url" ? { url: command.url } : { to: command.to };
  const moved = await navigate(tab, args, AbortSignal.timeout(60_000));
  if (moved.error) throw new Error(moved.error);
}

/** While the agent drives, the window only watches. */
function undriven(session: BrowserSession): void {
  if (session.status === "open" && session.control.holder === "agent")
    throw new Error("The agent has control of this browser. Take control first.");
}

export async function paneCommand(
  session: BrowserSession,
  command: PageCommand,
): Promise<BrowserReply> {
  switch (command.action) {
    case "watch":
      session.control.watched();
      await session.watch.watch(command.width, command.height);
      return {};
    case "unwatch":
      await session.watch.stop();
      return {};
    case "control":
      if (command.holder === "person") session.takeControl();
      else await session.giveControl();
      return { state: session.state() };
    case "decline":
      session.control.decline(command.id);
      return {};
    case "navigate":
      undriven(session);
      await move(session, command);
      return {};
    case "tab":
      undriven(session);
      if (command.operation === "new") await session.newTab();
      else if (command.id === undefined) throw new Error("tab needs an id.");
      else if (command.operation === "select") session.select(command.id);
      else await session.closeTab(command.id);
      return {};
    case "input": {
      const copied = await session.input(command.input);
      return copied ? { copied } : {};
    }
    case "files":
      await session.choice.receive(command);
      return {};
    case "logs": {
      const tab = session.mode === "devtools" ? session.active() : undefined;
      if (!tab) return { logs: [] };
      const log = command.source === "console" ? tab.console : tab.network;
      const entries = log.entries().filter((entry) => entry.id > command.after);
      return { logs: entries.slice(-LOG_ENTRIES) };
    }
    case "pause":
      return { picture: await session.pause(), state: session.state() };
    case "resume": {
      const marked = session.resume(command.drawing);
      return { ...(marked === undefined ? {} : { marked }), state: session.state() };
    }
    case "passkey":
      await session.passkeys.person(command.id, command.login);
      return {};
    case "saveLogin":
      await session.offers.choose(command.id, command.choice);
      return {};
  }
}
