import { untrack } from "svelte";
import { saveEditedImage } from "../desktop";
import { t } from "../i18n.svelte";
import type { RunStore } from "../run.svelte";
import { toast } from "../toast.svelte";
import type { Workspace } from "../workspace.svelte";
import { provideBrowserRequests } from "./requests";

/**
 * Where the chat's browser sits. With split view on, the agent's first one opens in the right
 * dock; otherwise it only gets a tab in the header. Call while a component is being set up.
 */
export function showAgentBrowser(
  run: RunStore,
  workspace: Workspace,
  splitShown: () => boolean,
  onPhone: () => boolean,
) {
  provideBrowserRequests({
    store: run.browser,
    canOpen: () => !onPhone(),
    open: async (chat) => {
      if (chat !== run.activeTask) await run.selectTask(chat);
      if (chat === run.activeTask) workspace.select("browser", splitShown());
    },
    chat: () => run.activeTask,
    async keep(chat, drawn, page) {
      const file = await saveEditedImage(
        `data:image/jpeg;base64,${drawn.picture}`,
        "browser-drawing",
      );
      if (!file) throw new Error(t("The drawing could not be saved."));
      return (marked) => {
        // The picture is a mention, as a pasted one is; the person's words stay as they are.
        const before = drawn.text ? `${drawn.text} ` : "";
        const sent =
          run.activeTask === chat &&
          run.submit(
            `${before}@${file.path}`,
            run.sendMode,
            [file.path],
            // Words without marks point at nothing.
            marked
              ? [
                  {
                    kind: "selection",
                    source: page,
                    label: t("Marked on the page"),
                    text: marked.slice(0, 60_000),
                  },
                ]
              : [],
            [{ start: before.length, path: file.path, label: "Image 1" }],
          );
        if (!sent) toast.error(t("The drawing was not sent."));
      };
    },
  });
  // A chat's browser may be older than this window, and its tab needs to know about it.
  $effect(() => {
    const chat = run.activeTask;
    untrack(() => void run.browser.sync(chat));
  });
  $effect(() => {
    const chat = run.activeTask;
    if (!run.browser.needsReveal(chat) || !splitShown()) return;
    untrack(() => {
      workspace.openInDock("browser");
      run.browser.markRevealed(chat);
    });
  });
  return {
    get present(): boolean {
      const state = run.browser.states[run.activeTask];
      return state !== undefined && state.status !== "closed";
    },
    /** What the Browser tab says while it waits to be looked at. */
    get status(): string | undefined {
      const mark = run.browser.mark(run.activeTask);
      if (mark === "waiting") return t("Waiting for you");
      return mark ? t("In use by the agent") : undefined;
    },
  };
}
