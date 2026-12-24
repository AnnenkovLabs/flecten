import { execFile } from "node:child_process";
import { homedir } from "node:os";

/** The computer the other browsers are installed on. Tests pass a made-up one. */
export interface Host {
  home: string;
  env: Record<string, string | undefined>;
  platform: NodeJS.Platform;
  /** Runs a key helper of the system; `undefined` when it is missing, refuses or takes too long. */
  run(
    command: string,
    args: string[],
    options: { signal: AbortSignal; timeoutMs: number; input?: string },
  ): Promise<string | undefined>;
}

export function thisHost(): Host {
  return {
    home: homedir(),
    env: process.env,
    platform: process.platform,
    run: (command, args, { signal, timeoutMs, input }) =>
      new Promise((resolve, reject) => {
        const child = execFile(
          command,
          args,
          { signal, timeout: timeoutMs, windowsHide: true },
          (error, stdout) => {
            if (signal.aborted) reject(signal.reason);
            else resolve(error ? undefined : stdout);
          },
        );
        child.stdin?.on("error", () => undefined);
        child.stdin?.end(input);
      }),
  };
}
