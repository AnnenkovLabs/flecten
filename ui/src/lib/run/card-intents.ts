import type { RunStore } from "../run.svelte";
import { listenIntents } from "./intents";

/** Routes what a thread card asks for to the chat the card stands in, and to no other. */
export function listenCards(run: RunStore): () => void {
  const chatOf = (id: string | undefined) => (id === undefined ? run : run.side.get(id));
  const owner = (sessionId: string) =>
    sessionId === run.sessionId() ? run : (run.side.get(sessionId) ?? run);
  return listenIntents({
    approval: (sessionId, id, choice, feedback) =>
      void owner(sessionId).task.respondApproval(sessionId, id, choice, feedback),
    questionAnswer: (sessionId, id, answers, note) =>
      void owner(sessionId).task.respondQuestion(sessionId, id, answers, note),
    questionDismiss: (sessionId, id, note) =>
      void owner(sessionId).task.dismissQuestion(sessionId, id, note),
    cancelTool: (chat, callId) => void chatOf(chat)?.task.cancelTool(callId),
    continueTask: (chat) => void chatOf(chat)?.controls.continue(),
    compactContext: (chat, focus) => void chatOf(chat)?.task.compact(focus),
    controlCompaction: (chat, action) => {
      const target = chatOf(chat);
      if (action === "stop") target?.controls.stop();
      else void target?.task.controlCompaction(action);
    },
    stopJob: (chat, id) => void chatOf(chat)?.task.stopJob(id),
  });
}
