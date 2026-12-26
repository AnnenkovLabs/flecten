import { expect, test } from "bun:test";
import { join } from "node:path";

const script = join(import.meta.dir, "../../scripts/time-limit.ts");
const limited = (minutes: string, code: string) =>
  Bun.spawnSync([process.execPath, script, minutes, process.execPath, "-e", code]);

test("a command keeps its exit code, and one that hangs is stopped and named", () => {
  expect(limited("1", "process.exit(3)").exitCode).toBe(3);
  const hung = limited("0.01", "setInterval(() => {}, 1000)");
  expect(hung.exitCode).not.toBe(0);
  expect(hung.stderr.toString()).toContain("Stopped after 0.01 minutes");
});
