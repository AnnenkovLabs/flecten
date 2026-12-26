import { existsSync } from "node:fs";
import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { CallArgs, CallName, CallReply } from "../../js/browser/calls";
import { BrowserHost } from "../../js/browser/host";
import type { PageCommand } from "../../js/browser/pane";
import { type Params, Peer } from "../../js/platform/peer";
import type { BrowserReply, BrowserState } from "../../shared/browser";

/** A Chrome of this machine, where the core would look first. */
export const chrome =
  Bun.which("google-chrome-stable") ??
  Bun.which("google-chrome") ??
  Bun.which("chromium") ??
  [
    "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
    "C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe",
  ].find((path) => existsSync(path));

type Answers = Record<string, (params: Params) => unknown>;

/** The browsers with this test in the place of the core, on the messages of the real one. */
export async function browserHost(answers: Answers = {}) {
  const folder = await mkdtemp(join(tmpdir(), "flb-"));
  const states = new Map<string, BrowserState>();
  const told: { method: string; params: Params }[] = [];
  const known: Answers = {
    engine: () => ({ path: chrome, addons: [], extensions: [] }),
    signIns: () => ({ cookies: [], origins: [] }),
    "signIns.keep": () => null,
    ...answers,
  };
  const core = new Peer((line) => host.peer.receive(line), {
    serve: async (method, params) => {
      const answer = known[method];
      if (!answer) throw new Error(`The test has no answer for ${method}`);
      return answer(params);
    },
    notified(method, params) {
      told.push({ method, params });
      const state = params.state as BrowserState | undefined;
      if (state) states.set(state.sessionId, state);
    },
  });
  const host: BrowserHost = new BrowserHost((line) => core.receive(line));
  const ask = <T>(method: string, params: Params, signal?: AbortSignal) =>
    core.request(method, params, signal) as Promise<T>;
  return {
    host,
    folder,
    states,
    told,
    ask,
    async open(sessionId: string, url?: string, more: Params = {}) {
      const profile = { id: "main", name: "" };
      const params = { sessionId, mode: "devtools", openedBy: "agent", extensions: false, profile };
      const { notes } = await ask<{ notes: string[] }>("browser.open", { ...params, ...more });
      await ask("browser.arrive", { sessionId, url });
      return notes;
    },
    /** Between two calls the core clears the step that the pane shows. */
    async idle(sessionId: string) {
      core.notify("browser.step", { sessionId });
      while (states.get(sessionId)?.step) await Bun.sleep(5);
    },
    call: <Name extends CallName>(
      sessionId: string,
      name: Name,
      args: CallArgs[Name],
      signal?: AbortSignal,
    ) => ask<CallReply>("browser.call", { sessionId, name, args, folder }, signal),
    pane: (command: PageCommand) =>
      ask<BrowserReply>("browser.pane", { sessionId: command.sessionId, command }),
    async close() {
      await host.close();
      await rm(folder, { recursive: true, force: true });
    },
  };
}
export type TestBrowserHost = Awaited<ReturnType<typeof browserHost>>;
