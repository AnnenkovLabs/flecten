import type { ReviewReply } from "../../../../shared/review";
import { requestAgent } from "../desktop";
import { fileViewer } from "../file-viewer.svelte";
import { i18n, t } from "../i18n.svelte";
import type { RunStore } from "../run.svelte";
import { ReviewStore } from "./store.svelte";

export function createReviewRuntime(
  run: RunStore,
  onShowChat: (sessionId?: string) => void,
): ReviewStore {
  return new ReviewStore({
    request: async (command): Promise<ReviewReply> => {
      const reply = await requestAgent(command as Parameters<typeof requestAgent>[0]);
      if (!reply.review) throw new Error("Review service returned an empty reply.");
      return reply.review;
    },
    openFile: (path: string, line?: number) => {
      void fileViewer.open(path, line);
    },
    startFixChat: async (prompt: string) => {
      run.newTask();
      if (!run.start(prompt)) {
        throw new Error(t("The chat could not start. Finish the current answer and try again."));
      }
      onShowChat(run.sessionId() ?? undefined);
    },
    language: () => i18n.locale,
  });
}
