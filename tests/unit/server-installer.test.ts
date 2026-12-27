import { describe, expect, test } from "bun:test";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";

const SCRIPT = resolve(import.meta.dir, "../../install/server.sh");
const script = readFileSync(SCRIPT, "utf8");
const part = (name: string) =>
  script.match(new RegExp(`^${name}\\(\\) \\{$.*?^\\}$`, "ms"))?.[0] ?? "";
const restart = part("restart_daemon");

/** Runs only `restart_daemon`, with the daemon, systemd and the clock played by shell functions. */
function run(agent: string, wait: number) {
  const stubs = `set -euo pipefail
PROFILE=/nowhere WAIT=${wait} CALLS=0
say() { echo "$*"; }
fail() { echo "$*"; exit 1; }
systemctl() { echo "systemctl $*"; }
sleep() { CALLS=$((CALLS + 1)); }
run_agent() { ${agent}; }`;
  const done = Bun.spawnSync(["bash", "-c", `${stubs}\n${restart}\nrestart_daemon`]);
  return { code: done.exitCode, out: done.stdout.toString() };
}

describe.skipIf(process.platform === "win32")("the server installer", () => {
  test("is valid shell", () => {
    expect(Bun.spawnSync(["bash", "-n", SCRIPT]).exitCode).toBe(0);
  });

  test("waits for work to end and never cuts it off", () => {
    const later = run('[ "$2" = status ] || [ "$CALLS" -ge 2 ]', 1);
    expect(later.code).toBe(0);
    expect(later.out).toContain("waiting up to 1 minutes");
    expect(later.out).not.toContain("systemctl");

    const never = run('[ "$2" = status ]', 0);
    expect(never.code).toBe(1);
    expect(never.out).toContain("still running");
    expect(never.out).not.toContain("systemctl restart flectend.service");
  });

  test("swaps whole folders and puts the old one back when the swap fails", () => {
    const root = mkdtempSync(join(tmpdir(), "flecten-swap-"));
    const prefix = join(root, "flecten");
    const swap = () =>
      Bun.spawnSync([
        "bash",
        "-c",
        `set -euo pipefail\nPREFIX=${prefix}\nfail() { echo "$*"; exit 1; }\n${part("swap_program")}\n${part("restore_program")}\nswap_program`,
      ]);
    const write = (folder: string, name: string) => {
      mkdirSync(folder, { recursive: true });
      writeFileSync(join(folder, name), name);
    };
    write(prefix, "old");
    // Nothing was built: the second rename fails.
    expect(swap().exitCode).toBe(1);
    expect(existsSync(join(prefix, "old"))).toBe(true);
    write(`${prefix}.new`, "new");
    expect(swap().exitCode).toBe(0);
    expect(existsSync(join(prefix, "new")) && !existsSync(join(prefix, "old"))).toBe(true);
    expect(existsSync(join(`${prefix}.old`, "old"))).toBe(true);
    rmSync(root, { recursive: true, force: true });
  });

  test("restarts a daemon that does not answer", () => {
    const hung = run("return 1", 1);
    expect(hung.code).toBe(0);
    expect(hung.out).toContain("systemctl restart flectend.service");
  });
});
