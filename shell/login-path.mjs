import { execFile } from "node:child_process";

/**
 * An app opened from the Dock gets the PATH of launchd, not the one of the person's shell, so git
 * hooks and commands miss tools such as a `node` of nvm. Null when the shell does not answer.
 */
export function loginPath(env = process.env, run = execFile) {
  return new Promise((resolve) => {
    if (!env.SHELL) return resolve(null);
    // The last line, after whatever the profile prints.
    const args = ["-ilc", 'echo; printf %s "$PATH"'];
    const child = run(env.SHELL, args, { timeout: 5000, env }, (error, stdout) => {
      resolve((!error && String(stdout).split("\n").at(-1).trim()) || null);
    });
    child?.stdin?.end();
  });
}
