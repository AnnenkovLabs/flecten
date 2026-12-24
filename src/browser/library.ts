import type { BrowserLibraryCommand, BrowserLibraryReply } from "../../shared/browser-library";
import type { Installed } from "./extensions";
import type { BrowserService } from "./service";

/** Settings, section "Browser". The person's window only: no tool reaches it. */

const FETCH_MS = 3 * 60_000;

function installed({ failed = [], ...extension }: Installed): BrowserLibraryReply {
  const [failedBuild] = failed;
  return { extension, ...(failedBuild ? { failedBuild } : {}) };
}

export async function libraryCommand(
  service: BrowserService,
  command: BrowserLibraryCommand,
): Promise<BrowserLibraryReply> {
  const { vault, extensions, history } = service;
  const logins = async () => ({ logins: await vault.logins.list() });
  const contacts = async () => ({ contacts: await vault.contacts.list() });
  const listed = async () => ({ extensions: await extensions.list() });
  const profiles = async () => ({ profiles: await vault.profiles.list() });
  const using = (id: string) => service.sessions().filter((session) => session.profile === id);
  switch (command.action) {
    case "vault.state":
      return { vault: await vault.state() };
    case "vault.unlock":
      await vault.unlock(command.password);
      await service.restoreLogins();
      return { vault: await vault.state() };
    case "vault.lock":
      vault.lock();
      return { vault: await vault.state() };
    case "vault.password":
      await vault.password(command);
      return { vault: await vault.state() };
    case "logins.list":
      return { logins: await vault.logins.list(command.find) };
    case "logins.save":
      return { login: await vault.logins.save(command.login) };
    case "logins.delete":
      await vault.logins.delete(command.ids);
      return logins();
    case "logins.reveal":
      return { secret: await vault.logins.reveal(command.id, command.what) };
    case "logins.generate":
      return { secret: { value: vault.logins.generate(command) } };
    case "profiles.list":
      return profiles();
    case "profiles.save": {
      const { id, name } = await vault.profiles.save(command);
      for (const session of using(id)) {
        session.options.profile.name = name;
        session.publish();
      }
      return profiles();
    }
    case "profiles.delete":
      await vault.profiles.delete(command.id);
      // Closed afterwards: what they hold has no profile to go back to.
      await Promise.all(
        using(command.id).map((session) => service.closeSession(session.options.sessionId)),
      );
      return profiles();
    case "contacts.list":
      return contacts();
    case "contacts.save":
      await vault.contacts.save(command.contact);
      return contacts();
    case "contacts.delete":
      await vault.contacts.delete(command.id);
      return contacts();
    case "privacy.get":
      return { privacy: await vault.privacy.get() };
    case "privacy.save":
      await vault.privacy.save(command.privacy);
      await history.prune();
      return { privacy: command.privacy };
    case "extensions.list":
      return listed();
    case "extensions.inspect":
      return { offer: await extensions.inspect(command.from, AbortSignal.timeout(FETCH_MS)) };
    case "extensions.install": {
      const { from, modes, other } = command;
      const signal = AbortSignal.timeout(FETCH_MS);
      return installed(await extensions.install(from, signal, { modes, other }));
    }
    case "extensions.pair": {
      const signal = AbortSignal.timeout(FETCH_MS);
      return installed(await extensions.pair(command.id, command.other, signal));
    }
    case "extensions.enable":
      return { extension: await extensions.enable(command.id, command.enabled) };
    case "extensions.update":
      return installed(await extensions.update(command.id, AbortSignal.timeout(FETCH_MS)));
    case "extensions.remove":
      await extensions.remove(command.id);
      return listed();
    case "history.list":
      return { visits: await history.list(command) };
    case "history.delete":
      await history.remove(command.ids);
      return {};
    case "history.clear":
      await history.clear(command.since);
      return {};
  }
}
