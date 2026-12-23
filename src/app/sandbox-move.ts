import { setHold } from "../security/holds";
import type { AppService } from "./service";

const SETTLE_MS = 200;

export interface Arrival {
  /** What the agent is told when it continues in the new folder. */
  notice: string;
  /** The folder it now works in. */
  cwd: string;
}

export type MoveTime = "now" | "next_turn";

/** Running subagents and background commands belong to the folder the chat would leave. */
export function assertNothingRuns(app: AppService, sessionId: string): void {
  const jobs = app.session.activity().find((entry) => entry.sessionId === sessionId)?.jobs ?? 0;
  if (jobs > 0)
    throw new Error(
      "Subagents or background commands are still running in this folder. Wait for them or stop them, then try again.",
    );
}

/**
 * Makes a chat work in the folder its sandbox record names by now. The folder of a run is
 * fixed when it starts, so a busy chat moves when its run ends and then continues by itself;
 * until then it may change nothing. `arrive` runs once the old folder is let go.
 */
export async function moveChat(
  app: AppService,
  sessionId: string,
  arrive: () => Promise<Arrival>,
): Promise<MoveTime> {
  const move = async (carryOn: boolean) => {
    await app.session.flush(sessionId);
    await app.session.close(sessionId);
    setHold(sessionId, "move", false);
    const { notice, cwd } = await arrive();
    app.git?.changed(cwd);
    if (carryOn) await app.session.send({ type: "run", sessionId, prompt: notice, internal: true });
  };
  if (!app.session.busy(sessionId)) {
    await move(false);
    return "now";
  }
  setHold(sessionId, "move", true);
  // A run the user stopped, or one that failed, does not go on by itself.
  let carryOn = false;
  let waiting = false;
  const settle = () => {
    setTimeout(() => {
      if (app.session.busy(sessionId)) return settle();
      unsubscribe();
      void move(carryOn)
        .catch((error: unknown) =>
          app.session.publish({
            type: "error",
            sessionId,
            code: "move_failed",
            message: error instanceof Error ? error.message : String(error),
          }),
        )
        .finally(() => setHold(sessionId, "move", false));
    }, SETTLE_MS);
  };
  const unsubscribe = app.session.subscribe((event) => {
    const inner = event.type === "worker.event" ? event.event : event;
    if (inner.type !== "session.finished" || !("sessionId" in event)) return;
    if (event.sessionId !== sessionId) return;
    carryOn = inner.result.stopReason === "done" || inner.result.stopReason === "end";
    if (waiting) return;
    waiting = true;
    settle();
  });
  return "next_turn";
}
