import { describe, expect, test } from "bun:test";
// @ts-expect-error The shell is plain JavaScript without declarations.
import { loginPath } from "../../shell/login-path.mjs";

type Done = (error: Error | null, stdout: string) => void;

describe("PATH of the login shell", () => {
  test("is the last line the shell prints, and nothing when it fails", async () => {
    const answers =
      (error: Error | null, stdout: string) =>
      (_shell: string, _args: string[], _options: unknown, done: Done) =>
        done(error, stdout);
    const env = { SHELL: "/bin/zsh" };
    expect(await loginPath(env, answers(null, "welcome\n\n/opt/bin:/usr/bin"))).toBe(
      "/opt/bin:/usr/bin",
    );
    expect(await loginPath(env, answers(new Error("timed out"), ""))).toBeNull();
    expect(await loginPath({}, answers(null, "/x"))).toBeNull();
  });
});
