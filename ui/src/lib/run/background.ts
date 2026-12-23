import { t } from "../i18n.svelte";
import { toast } from "../toast.svelte";
import type { AgentSessionSummary } from "../types";
import { finishedLabel } from "./sessions";
import { hasCheckpoint } from "./thread-artifacts";
import type { SessionEvent } from "./view.svelte";

/** Only actionable changes in a task behind the visible conversation interrupt the user. */
export function backgroundEvent(
  event: SessionEvent,
  sessions: readonly AgentSessionSummary[],
  refresh: () => void,
): void {
  const session = sessions.find((entry) => entry.id === event.sessionId);
  const title = session?.title || t("task");
  switch (event.type) {
    case "session.finished":
      // The chat that leads this one reports a quiet finish itself.
      if (
        (event.result.stopReason === "done" || event.result.stopReason === "end") &&
        sessions.some((entry) => entry.id === session?.startedBy?.chat)
      )
        return;
      toast.show(`«${title}»: ${finishedLabel(event.result.stopReason)}`);
      return;
    case "approval.requested":
      toast.show(t("“{0}” is waiting for permission: {1}", [title, event.approval.tool]));
      return;
    case "job.finished":
      if (event.notify) toast.show(t("“{0}”: background command finished", [title]));
      if (event.checkpoint !== undefined) refresh();
      return;
    case "tool.finished":
      if (hasCheckpoint(event.result)) refresh();
      return;
  }
}
