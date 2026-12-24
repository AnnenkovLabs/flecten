import type { BrowserCommand, BrowserReply, LoginImportResult } from "../../shared/browser";
import { MAIN_PROFILE } from "../../shared/browser-library";
import { navigate } from "./calls";
import { importLogins, importPasswordFile, loginSites, loginSources } from "./logins";
import { hostOf, underAny } from "./logins/sites";
import type { BrowserService } from "./service";
import type { BrowserSession } from "./session";

/** What the person does in the pane. Login import is theirs alone: no tool reaches it. */

const READ_MS = 3 * 60_000;
const LOG_ENTRIES = 500;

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

function announce(sessions: BrowserSession[], imported: LoginImportResult): void {
  for (const session of sessions)
    session.notices.push(`Logins were imported: ${imported.sites} sites are signed in now.`);
}

/** While the agent drives, the window only watches. */
function driven(service: BrowserService, sessionId: string): BrowserSession | undefined {
  const session = service.session(sessionId);
  if (session?.status === "open" && session.control.holder === "agent")
    throw new Error("The agent has control of this browser. Take control first.");
  return session;
}

export async function browserCommand(
  service: BrowserService,
  command: BrowserCommand,
): Promise<BrowserReply> {
  const { vault } = service;
  switch (command.action) {
    case "state": {
      const state = service.session(command.sessionId)?.state() ?? null;
      return { state, offerImport: !(await vault.offered()) };
    }
    case "watch": {
      const session = service.session(command.sessionId);
      session?.control.watched();
      await session?.watch.watch(command.width, command.height);
      return {};
    }
    case "control": {
      const session = service.session(command.sessionId);
      if (command.holder === "person") session?.takeControl();
      else await session?.giveControl();
      return { state: session?.state() ?? null };
    }
    case "decline":
      service.session(command.sessionId)?.control.decline(command.id);
      return {};
    case "unwatch":
      await service.session(command.sessionId)?.watch.stop();
      return {};
    case "open": {
      driven(service, command.sessionId);
      const signal = AbortSignal.timeout(30 * 60_000);
      const opened = await service.open(
        command.sessionId,
        command.mode,
        command.url,
        "person",
        signal,
        command.extensions,
        command.profile,
      );
      if (opened.error) throw new Error(opened.error);
      return { state: service.session(command.sessionId)?.state() ?? null };
    }
    case "close":
      driven(service, command.sessionId);
      await service.closeSession(command.sessionId);
      return { state: null };
    case "navigate": {
      const session = driven(service, command.sessionId);
      if (session) await move(session, command);
      return {};
    }
    case "tab": {
      const session = driven(service, command.sessionId);
      if (!session) return {};
      if (command.operation === "new") await session.newTab();
      else if (command.id === undefined) throw new Error("tab needs an id.");
      else if (command.operation === "select") session.select(command.id);
      else await session.closeTab(command.id);
      return {};
    }
    case "input":
      await service.session(command.sessionId)?.input(command.input);
      return {};
    case "logs": {
      const session = service.session(command.sessionId);
      const tab = session?.mode === "devtools" ? session.active() : undefined;
      if (!tab) return { logs: [] };
      const log = command.source === "console" ? tab.console : tab.network;
      const entries = log.entries().filter((entry) => entry.id > command.after);
      return { logs: entries.slice(-LOG_ENTRIES) };
    }
    case "pause": {
      const session = service.session(command.sessionId);
      const picture = await session?.pause();
      return { ...(picture ? { picture } : {}), state: session?.state() ?? null };
    }
    case "resume": {
      const session = service.session(command.sessionId);
      const marked = session?.resume(command.drawing);
      return {
        ...(marked === undefined ? {} : { marked: await service.privacy.hide(marked) }),
        state: session?.state() ?? null,
      };
    }
    case "passkey":
      await service.session(command.sessionId)?.passkeys.person(command.id, command.login);
      return {};
    case "saveLogin":
      await service.session(command.sessionId)?.offers.choose(command.id, command.choice);
      return {};
    case "logins.sources":
      return { sources: await loginSources() };
    case "logins.sites":
      return { sites: await loginSites(command.source, AbortSignal.timeout(READ_MS)) };
    case "logins.import": {
      const imported = await importLogins(
        vault,
        command.source,
        command.sites,
        command.kinds,
        AbortSignal.timeout(READ_MS),
        undefined,
        command.profile,
      );
      await vault.markOffered();
      let signedIn = service.sessions();
      if (command.kinds.includes("cookies")) {
        const profile = command.profile ?? MAIN_PROFILE;
        signedIn = signedIn.filter((session) => session.profile === profile);
        const chosen = new Set(command.sites);
        const cookies = (await vault.storageState(profile)).cookies.filter((cookie) =>
          underAny(hostOf(cookie.domain), chosen),
        );
        await Promise.all(signedIn.map((session) => session.addCookies(cookies)));
      }
      announce(signedIn, imported);
      return { imported };
    }
    case "logins.importFile": {
      const imported = await importPasswordFile(vault, command.text);
      await vault.markOffered();
      announce(service.sessions(), imported);
      return { imported };
    }
    case "logins.list":
      return { sites: await vault.list() };
    case "logins.remove":
      await vault.remove(command.sites);
      await Promise.all(service.sessions().map((session) => session.removeSites(command.sites)));
      return { sites: await vault.list() };
    case "logins.offered":
      await vault.markOffered();
      return {};
  }
}
