import type { Command, RunResult } from "../../core/types";
import type { SessionPool } from "../session-pool";

/**
 * Sends a run and resolves as soon as it has really started; the run itself goes on.
 * Rejects when it ends or fails without ever starting.
 */
export function startRun(
  pool: Pick<SessionPool, "send" | "subscribe">,
  command: Extract<Command, { type: "run" }> & { sessionId: string },
): Promise<void> {
  return new Promise((resolve, reject) => {
    const unsubscribe = pool.subscribe((event) => {
      if (event.type !== "session.started" || event.sessionId !== command.sessionId) return;
      unsubscribe();
      resolve();
    });
    const fail = (error: unknown) => {
      unsubscribe();
      reject(error);
    };
    void pool.send(command).then((result) => {
      fail(new Error((result as RunResult | undefined)?.summary || "The chat did not start."));
    }, fail);
  });
}
