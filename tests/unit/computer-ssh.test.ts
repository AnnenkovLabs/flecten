import { afterEach, beforeEach, describe, expect, test } from "bun:test";
import { existsSync } from "node:fs";
import { chmod, mkdir, mkdtemp, readdir, readFile, rm, symlink, writeFile } from "node:fs/promises";
import { createServer } from "node:net";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import packageJson from "../../package.json";
import type { ComputerStep } from "../../shared/computers";
import { openTunnel, prepareSsh, sshHosts } from "../../src/computers/ssh";
import { runHostCli } from "../../src/daemon/cli";
import { cleanupDaemons, tempDirectory, testDaemon, waitFor } from "../helpers/daemon";

const HOST = "studio.invalid";
const VERSION = packageJson.version;
const SCRIPT = resolve(import.meta.dir, "../../install/computer.sh");
/** The script would find and run a Flecten installed on the machine of the tests. */
const INSTALLED = ["/opt/Flecten", "/opt/flecten", "/Applications/Flecten.app"].some(existsSync);

const SSH = `#!/bin/sh
printf '%s\\n' "$*" >>"$FAKE_DIR/ssh.log"
if [ -n "$FAKE_FAIL" ]; then echo "$FAKE_FAIL" >&2; exit 255; fi
for arg; do
  if [ "$arg" = -N ]; then exec "$FAKE_BUN" "$FAKE_DIR/forward.js" "$@"; fi
done
while [ "$1" != -- ]; do shift; done
shift 2
echo "Welcome to the other computer"
HOME=$FAKE_HOME exec "$@"
`;

const FORWARD = `const [, local, , remote] = process.argv[process.argv.indexOf("-L") + 1].split(":");
Bun.serve({
  hostname: "127.0.0.1",
  port: Number(local),
  fetch: () => fetch("http://127.0.0.1:" + remote),
});
await Bun.write(process.env.FAKE_DIR + "/forward.pid", String(process.pid));
`;

const AGENT = `#!/bin/sh
echo "$*" >>"$HOME/agent.log"
case "$2" in
  status) [ -f "$HOME/running" ] ;;
  start) : >"$HOME/running" ;;
  remote)
    [ -z "$FAKE_OLD" ] || exit 2
    code='"ABCDEFGHJKLM"'
    for arg; do if [ "$arg" = --no-code ]; then code=null; fi; done
    printf '{"port":4318,"code":%s,"version":"x"}\\n' "$code" ;;
esac
`;

/** Serves the files of `$FAKE_DIR/release` in place of the download. */
const CURL = `#!/bin/sh
while [ "$1" != -o ]; do shift; done
cp "$FAKE_DIR/release/\${3##*/}" "$2"
`;

let dir: string;
let home: string;
let env: Record<string, string>;

async function executable(path: string, text: string) {
  await writeFile(path, text);
  await chmod(path, 0o755);
}

const own = () => join(home, ".local/share/flecten/agent");
const log = (path: string) => readFile(path, "utf8").catch(() => "");

async function ownAgent(version = VERSION) {
  await mkdir(own(), { recursive: true });
  await executable(join(own(), "flecten-agent"), AGENT);
  await writeFile(join(own(), "version"), `${version}\n`);
}

async function prepare(options: { install?: boolean; pair?: boolean; env?: object } = {}) {
  const steps: ComputerStep[] = [];
  const ready = await prepareSsh(HOST, {
    install: options.install ?? false,
    pair: options.pair ?? true,
    step: (step) => steps.push(step),
    signal: AbortSignal.timeout(15_000),
    env: { ...env, ...options.env },
  });
  return { ready, steps };
}

const alive = (pid: number) => {
  try {
    return process.kill(pid, 0);
  } catch {
    return false;
  }
};

describe.skipIf(process.platform === "win32")("another computer over ssh", () => {
  beforeEach(async () => {
    dir = await mkdtemp(join(tmpdir(), "flecten-ssh-"));
    home = join(dir, "home");
    await mkdir(join(dir, "bin"));
    await mkdir(home);
    await executable(join(dir, "bin/ssh"), SSH);
    await writeFile(join(dir, "forward.js"), FORWARD);
    env = {
      PATH: `${join(dir, "bin")}:/usr/bin:/bin`,
      FAKE_DIR: dir,
      FAKE_HOME: home,
      FAKE_BUN: process.execPath,
    };
  });

  afterEach(async () => {
    await cleanupDaemons();
    await rm(dir, { recursive: true, force: true });
  });

  test("the installer is valid shell", () => {
    expect(Bun.spawnSync(["sh", "-n", SCRIPT]).exitCode).toBe(0);
  });

  test("starts Flecten there and returns its port and code", async () => {
    await ownAgent();
    const first = await prepare();
    expect(first.ready).toEqual({ port: 4318, code: "ABCDEFGHJKLM" });
    expect(first.steps).toEqual(["connecting", "checking", "starting", "pairing"]);
    expect(await log(join(home, "agent.log"))).toContain("host start --profile");
    expect(await log(join(dir, "ssh.log"))).toContain(
      `-o BatchMode=yes -o ConnectTimeout=10 -o ServerAliveInterval=15 -o ServerAliveCountMax=3 -- ${HOST} sh -s -- ${VERSION} 0 1`,
    );
    expect((await prepare({ pair: false })).ready.code).toBeNull();
  }, 20_000);

  test.skipIf(INSTALLED)("says when Flecten is not there", async () => {
    await expect(prepare()).rejects.toMatchObject({ reason: "ssh_missing" });
  });

  test("says when the Flecten there is too old", async () => {
    await ownAgent();
    await writeFile(join(home, "running"), "");
    await expect(prepare({ env: { FAKE_OLD: "1" } })).rejects.toMatchObject({ reason: "version" });
  });

  test.skipIf(INSTALLED || process.platform !== "linux")(
    "installs and updates its own copy, only with a matching checksum",
    async () => {
      const release = join(dir, "release");
      const name = `flecten-server-${VERSION}-linux-${process.arch}.tar.gz`;
      await mkdir(join(dir, "pack"));
      await mkdir(release);
      await executable(join(dir, "pack/flecten-agent"), AGENT);
      const tar = ["tar", "-czf", join(release, name), "-C", join(dir, "pack"), "."];
      expect(Bun.spawnSync(tar).exitCode).toBe(0);
      const hash = new Bun.CryptoHasher("sha256")
        .update(await Bun.file(join(release, name)).arrayBuffer())
        .digest("hex");
      await writeFile(join(release, "SHA256SUMS.txt"), `${hash}  ${name}\n`);
      await executable(join(dir, "bin/curl"), CURL);

      const fresh = await prepare({ install: true });
      expect(fresh.steps).toContain("installing");
      expect(await log(join(own(), "version"))).toBe(`${VERSION}\n`);
      expect(await log(join(home, "agent.log"))).not.toContain("host restart");

      await writeFile(join(own(), "version"), "0.0.1\n");
      await prepare({ install: true });
      expect(await log(join(home, "agent.log"))).toContain("host restart");
      expect(await readdir(join(home, ".local/share/flecten"))).toEqual(["agent"]);

      await writeFile(join(own(), "version"), "0.0.1\n");
      await writeFile(join(release, "SHA256SUMS.txt"), `${"0".repeat(64)}  ${name}\n`);
      await expect(prepare({ install: true })).rejects.toMatchObject({ reason: "ssh_install" });
      expect(await log(join(own(), "version"))).toBe("0.0.1\n");
      expect(await readdir(join(home, ".local/share/flecten"))).toEqual(["agent"]);
    },
    30_000,
  );

  test.each([
    ["Host key verification failed.", "ssh_host_key"],
    ["alex@studio: Permission denied (publickey).", "ssh_login"],
    ["ssh: Could not resolve hostname studio", "ssh_unreachable"],
  ])("maps the failure %p of ssh", async (message, reason) => {
    const failing = { ...env, FAKE_FAIL: message };
    await expect(prepare({ env: failing })).rejects.toMatchObject({ reason });
    await expect(
      openTunnel(HOST, 4318, { signal: AbortSignal.timeout(10_000), env: failing }),
    ).rejects.toMatchObject({ reason });
  });

  test("refuses a destination that is an option, and a computer without ssh", async () => {
    const options = { signal: AbortSignal.timeout(5_000), env };
    for (const host of ["-oProxyCommand=x", "two words", ""])
      await expect(openTunnel(host, 4318, options)).rejects.toMatchObject({
        reason: "bad_address",
      });
    expect(existsSync(join(dir, "ssh.log"))).toBe(false);
    await expect(openTunnel(HOST, 4318, { ...options, env: { PATH: home } })).rejects.toMatchObject(
      { reason: "ssh_client" },
    );
  });

  test("keeps a tunnel until it is closed, aborted or lost", async () => {
    const target = Bun.serve({
      hostname: "127.0.0.1",
      port: 0,
      fetch: () => new Response("there"),
    });
    const open = async (signal = AbortSignal.timeout(10_000)) => {
      const tunnel = await openTunnel(HOST, target.port as number, { signal, env });
      expect(await (await fetch(tunnel.url)).text()).toBe("there");
      let pid = 0;
      await waitFor(async () => {
        pid = Number(await log(join(dir, "forward.pid")));
        return pid > 0;
      });
      await rm(join(dir, "forward.pid"));
      return { tunnel, pid };
    };
    try {
      const closed = await open();
      closed.tunnel.close();
      await closed.tunnel.closed;
      const abort = new AbortController();
      const aborted = await open(abort.signal);
      abort.abort();
      await aborted.tunnel.closed;
      const lost = await open();
      process.kill(lost.pid, "SIGKILL");
      await lost.tunnel.closed;
      expect([closed.pid, aborted.pid, lost.pid].filter(alive)).toEqual([]);
      expect(await log(join(dir, "ssh.log"))).toContain("-N -o ExitOnForwardFailure=yes");
    } finally {
      await target.stop(true);
    }
  }, 20_000);

  test("suggests the hosts of the ssh configuration", async () => {
    const ssh = join(dir, ".ssh");
    await mkdir(join(ssh, "conf.d"), { recursive: true });
    await writeFile(
      join(ssh, "config"),
      "# Host commented\nHost studio alex@box\n  HostName 10.0.0.2\nHost *.lan !bad web-? mini # note\nInclude conf.d/*\nInclude=extra missing\nHost studio\n",
    );
    await writeFile(join(ssh, "conf.d/a"), "Host from-a\n");
    await writeFile(join(dir, "elsewhere"), "Host linked\r\n");
    await symlink(join(dir, "elsewhere"), join(ssh, "conf.d/b"));
    await writeFile(join(ssh, "extra"), 'host "extra"\nInclude extra\n');
    expect(await sshHosts(join(ssh, "config"))).toEqual([
      "studio",
      "alex@box",
      "mini",
      "from-a",
      "linked",
      "extra",
    ]);
    expect(await sshHosts(join(ssh, "none"))).toEqual([]);
  });

  test("`host remote computer` opens the loopback listener without a public tunnel", async () => {
    const port = await new Promise<number>((done) => {
      const server = createServer().listen(0, "127.0.0.1", () => {
        const { port } = server.address() as { port: number };
        server.close(() => done(port));
      });
    });
    const profile = await tempDirectory("flecten-ssh-profile-");
    await mkdir(join(profile, "remote"));
    await writeFile(
      join(profile, "remote/config.json"),
      JSON.stringify({ port, keepAwake: false, cloudflare: { mode: "quick" } }),
    );
    const { client } = await testDaemon({ profile });
    const computer = async (...flags: string[]) => {
      let out = "";
      const code = await runHostCli(["remote", "computer", "--profile", profile, ...flags], {
        out: (text) => {
          out += text;
        },
        err: () => {},
        env: {},
        cwd: dir,
        stopRequested: async () => {},
        atExit: () => {},
      });
      expect(code).toBe(0);
      return JSON.parse(out) as { port: number; code: string | null; version: string };
    };
    const first = await computer();
    expect(first).toEqual({ port, code: expect.any(String), version: VERSION });
    expect(first.code).toHaveLength(12);
    const state = await client.remote("status");
    expect(state).toMatchObject({ enabled: true, lan: false });
    expect("routes" in state && state.routes.filter((route) => route.status === "on")).toEqual([]);
    expect(await computer("--no-code")).toEqual({ port, code: null, version: VERSION });
    expect(await client.remote("status")).toEqual(state);
  });
});
