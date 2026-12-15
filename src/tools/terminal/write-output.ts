import type { TerminalSession } from "../../terminal/session";

const MAX_WRITE_WAIT_MS = 1000;
const OUTPUT_QUIET_MS = 80;

/** Collect fresh PTY output with a bounded wait; a silent command need not reply. */
export function waitForWriteOutput(
  session: TerminalSession,
  input: string,
  signal: AbortSignal,
): Promise<void> {
  if (signal.aborted) return Promise.resolve();
  return new Promise((resolve, reject) => {
    let quiet: ReturnType<typeof setTimeout> | undefined;
    const cleanup = () => {
      clearTimeout(deadline);
      clearTimeout(quiet);
      unsubscribe();
      signal.removeEventListener("abort", finish);
    };
    const finish = () => {
      cleanup();
      resolve();
    };
    const deadline = setTimeout(finish, MAX_WRITE_WAIT_MS);
    const unsubscribe = session.onEvent((event) => {
      if (event.type === "exit" || event.type === "error") finish();
      else if (event.type === "data") {
        clearTimeout(quiet);
        quiet = setTimeout(finish, OUTPUT_QUIET_MS);
      }
    });
    signal.addEventListener("abort", finish, { once: true });
    try {
      session.write(input);
    } catch (error) {
      cleanup();
      reject(error);
    }
  });
}
