/**
 * Runs one operation on a child's stdin whose failure is already covered by the child's exit.
 * Bun reports a closed pipe two ways: a throw, or, when the pipe was full, a promise that
 * rejects with EPIPE once the child dies. Left unhandled, that rejection ends the whole agent.
 */
export function settleChildPipe(operation: () => unknown): void {
  try {
    void Promise.resolve(operation()).catch(() => undefined);
  } catch {
    // The child already closed its stdin; its exit status tells the caller.
  }
}
