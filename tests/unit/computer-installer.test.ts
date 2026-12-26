import { describe, expect, test } from "bun:test";
import { resolve } from "node:path";

const SCRIPT = resolve(import.meta.dir, "../../install/computer.sh");

describe.skipIf(process.platform === "win32")("another computer over ssh", () => {
  test("the installer is valid shell", () => {
    expect(Bun.spawnSync(["sh", "-n", SCRIPT]).exitCode).toBe(0);
  });
});
