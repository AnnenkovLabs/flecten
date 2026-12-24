import { chatGptPool } from "../providers/chatgpt/pool";
import { disposeAppService } from "./service-policy";
import type { AppService } from "./service-types";

interface Disposable {
  dispose(): unknown;
}
interface Settling {
  settled(): unknown;
}

/** Shutdown order: stop what starts work, then the sessions, then wait for every write. */
export function appDisposal(parts: {
  lines?: { stop(): unknown } | undefined;
  review: Disposable;
  smallTasks: Disposable;
  skillRuntime: Disposable;
  providerRefresh: Disposable;
  retention: Settling;
  git?: Disposable | undefined;
  pulls?: Disposable | undefined;
  chats?: Disposable | undefined;
  atlas: AppService["atlas"];
  voice: Disposable;
  vr: Disposable;
  extensionControl: { close(): unknown };
  twin: Disposable;
  ideTerminal: Disposable;
  browser: Disposable;
  pool: Disposable;
  models: Settling;
  writes: Settling;
  shell: Settling;
  pruning: Promise<unknown>;
  logs: { closeAll(): unknown };
  modules: Disposable;
  providers: { clearDrafts(): unknown };
  extensions(): Disposable;
}) {
  return () =>
    disposeAppService([
      () => parts.lines?.stop(),
      () =>
        Promise.all([
          parts.review.dispose(),
          parts.smallTasks.dispose(),
          parts.skillRuntime.dispose(),
          parts.providerRefresh.dispose(),
          parts.retention.settled(),
          parts.git?.dispose(),
          parts.pulls?.dispose(),
          parts.chats?.dispose(),
        ]),
      () => {
        parts.atlas.close();
        parts.voice.dispose();
        parts.vr.dispose();
        chatGptPool.cancelLogin();
        parts.extensionControl.close();
      },
      () =>
        Promise.all([
          parts.twin.dispose(),
          parts.ideTerminal.dispose(),
          parts.browser.dispose(),
          parts.pool.dispose(),
        ]),
      () =>
        Promise.all([
          parts.models.settled(),
          parts.writes.settled(),
          parts.shell.settled(),
          parts.pruning,
        ]),
      () => parts.logs.closeAll(),
      () => parts.modules.dispose(),
      () => parts.providers.clearDrafts(),
      () => parts.extensions().dispose(),
    ]);
}
