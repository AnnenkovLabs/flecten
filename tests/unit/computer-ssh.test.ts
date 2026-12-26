import { afterEach, beforeEach, describe, expect, test } from "bun:test";
import { existsSync } from "node:fs";
import { chmod, mkdir, mkdtemp, readdir, readFile, rm, symlink, writeFile } from "node:fs/promises";
import { createServer } from "node:net";
import { tmpdir } from "node:os";
import { join } from "node:path";
import packageJson from "../../package.json";
import { AGENT } from "../helpers/agent-process";
import { openSocket, type TestSocket, tempDirectory, waitFor } from "../helpers/daemon-client";
import { cleanupHosts, type Host, hostCli, startHost } from "../helpers/host";

const HOST = "studio.invalid";
const VERSION = packageJson.version;
/** The script would find and run a Flecten installed on the machine of the tests. */
const INSTALLED = ["/opt/Flecten", "/opt/flecten", "/Applications/Flecten.app"].some(existsSync);

const SSH = `#!/bin/sh
printf '%s\\n' "$*" >>"$FAKE_DIR/ssh.log"
if [ -f "$FAKE_DIR/fail" ]; then cat "$FAKE_DIR/fail" >&2; exit 255; fi
for arg; do
  if [ "$arg" = -N ]; then exec "$FAKE_BUN" "$FAKE_DIR/forward.js" "$@"; fi
done
while [ "$1" != -- ]; do shift; done
shift 2
echo "Welcome to the other computer"
HOME=$FAKE_HOME exec "$@"
`;

/** Pipes bytes, so that sockets pass too. */
const FORWARD = `import { createConnection, createServer } from "node:net";
const [, local, , remote] = process.argv[process.argv.indexOf("-L") + 1].split(":");
createServer((from) => {
  const to = createConnection(Number(remote), "127.0.0.1");
  for (const [a, b] of [[from, to], [to, from]]) a.pipe(b).on("error", () => a.destroy());
}).listen(Number(local), "127.0.0.1");
await Bun.write(process.env.FAKE_DIR + "/forward.pid", String(process.pid));
`;

/** A Flecten over there that only writes down what it was asked. */
const FAKE_AGENT = `#!/bin/sh
echo "$*" >>"$HOME/agent.log"
case "$2" in
  status) [ -f "$HOME/running" ] ;;
  start) : >"$HOME/running" ;;
  remote)
    [ ! -f "$HOME/old" ] || exit 2
    printf '{"port":%s,"code":"ABCDEFGHJKLM","version":"x"}\\n' "$FAKE_PORT" ;;
esac
`;

/** Serves the files of `$FAKE_DIR/release` in place of the download. */
const CURL = `#!/bin/sh
while [ "$1" != -o ]; do shift; done
cp "$FAKE_DIR/release/\${3##*/}" "$2"
`;

let dir: string;
let home: string;
let port: number;
let hub: Host;
let workspace: string;
let socket: TestSocket;

async function executable(path: string, text: string) {
  await writeFile(path, text);
  await chmod(path, 0o755);
}

const own = () => join(home, ".local/share/flecten/agent");
const log = (path: string) => readFile(path, "utf8").catch(() => "");

async function ownAgent(place: (path: string) => Promise<unknown>) {
  await mkdir(own(), { recursive: true });
  await place(join(own(), "flecten-agent"));
  await writeFile(join(own(), "version"), `${VERSION}\n`);
}
const fakeAgent = () => ownAgent((path) => executable(path, FAKE_AGENT));

const freePort = () =>
  new Promise<number>((done) => {
    const server = createServer().listen(0, "127.0.0.1", () => {
      const { port } = server.address() as { port: number };
      server.close(() => done(port));
    });
  });

async function startHub(env: Record<string, string> = {}) {
  hub = await startHost({
    env: {
      PATH: `${join(dir, "bin")}:/usr/bin:/bin`,
      FAKE_DIR: dir,
      FAKE_HOME: home,
      FAKE_BUN: process.execPath,
      FAKE_PORT: String(port),
      ...env,
    },
  });
  workspace = (await hub.client.open(await tempDirectory("flecten-ssh-project-"))).id;
  socket = await openSocket(hub.record, workspace);
}

const command = (type: string, input: object = {}) =>
  hub.client.send(workspace, { type, ...input });
const add = (install = false, host = HOST) => command("computers.ssh", { host, install });
const steps = () =>
  socket.frames.flatMap(({ message }) => (message.type === "computers.step" ? message.step : []));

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
    port = await freePort();
    await mkdir(join(dir, "bin"));
    await mkdir(home);
    await executable(join(dir, "bin/ssh"), SSH);
    await writeFile(join(dir, "forward.js"), FORWARD);
  });

  afterEach(async () => {
    await cleanupHosts();
    await rm(dir, { recursive: true, force: true });
  });

  test("starts Flecten there, pairs through a tunnel and keeps one until it is removed", async () => {
    await ownAgent((path) => symlink(AGENT, path));
    const profile = join(home, ".flecten");
    const remote = { port, keepAwake: false, cloudflare: { mode: "quick" } };
    await mkdir(join(profile, "remote"), { recursive: true });
    await writeFile(join(profile, "remote/config.json"), JSON.stringify(remote));
    const forward = async (not = 0) => {
      let pid = 0;
      await waitFor(async () => {
        pid = Number(await log(join(dir, "forward.pid")));
        return pid > 0 && pid !== not && alive(pid);
      }, 20_000);
      return pid;
    };
    const status = async () => {
      const { computers } = await command("computers.list");
      return (computers as { status: string }[])[0]?.status;
    };
    try {
      await startHub();
      const added = await add();
      expect(added).toMatchObject({
        ok: true,
        computer: { route: "ssh", status: "online", version: VERSION },
      });
      expect(steps()).toEqual(["connecting", "checking", "starting", "pairing"]);
      const asked = await log(join(dir, "ssh.log"));
      expect(asked).toContain(
        `-o BatchMode=yes -o ConnectTimeout=10 -o ServerAliveInterval=15 -o ServerAliveCountMax=3 -- ${HOST} sh -s -- ${VERSION} 0 1`,
      );
      expect(asked).toContain("-N -o ExitOnForwardFailure=yes");
      expect(await add()).toMatchObject({ ok: false, code: "known" });
      const { id } = added.computer as { id: string };
      expect(await command("computers.update", { id })).toMatchObject({ ok: true });

      // A lost tunnel is opened again.
      const first = await forward();
      process.kill(first, "SIGKILL");
      const second = await forward(first);
      await waitFor(async () => (await status()) === "online", 20_000);
      expect(await command("computers.remove", { id })).toMatchObject({ ok: true });
      await waitFor(() => !alive(second));

      // The other computer listens on its loopback only, without a public tunnel.
      const computer = async (...flags: string[]) =>
        JSON.parse((await hostCli(profile, dir, "remote", "computer", ...flags)).out);
      const code = expect.stringMatching(/^.{12}$/);
      expect(await computer()).toEqual({ port, code, version: VERSION });
      expect(await computer("--no-code")).toEqual({ port, code: null, version: VERSION });
      const state = JSON.parse((await hostCli(profile, dir, "remote", "status", "--json")).out);
      expect(state).toMatchObject({ enabled: true, lan: false });
      expect(state.routes.filter((route: { status: string }) => route.status === "on")).toEqual([]);
    } finally {
      await hostCli(profile, dir, "stop");
    }
  }, 60_000);

  test("says why a computer cannot be added", async () => {
    await startHub();
    const refused = async (code: string, host = HOST) =>
      expect(await add(false, host)).toMatchObject({ ok: false, code });
    await refused("bad_address", "two words");
    expect(await add(false, "-oProxyCommand=x")).toMatchObject({ ok: false });
    expect(await add(false, "")).toMatchObject({ ok: false });
    expect(existsSync(join(dir, "ssh.log"))).toBe(false);
    if (!INSTALLED) await refused("ssh_missing");
    for (const [message, code] of [
      ["Host key verification failed.", "ssh_host_key"],
      ["alex@studio: Permission denied (publickey).", "ssh_login"],
      ["ssh: Could not resolve hostname studio", "ssh_unreachable"],
    ] as const) {
      await writeFile(join(dir, "fail"), message);
      await refused(code);
    }
    await rm(join(dir, "fail"));
    await fakeAgent();
    await writeFile(join(home, "running"), "");
    await writeFile(join(home, "old"), "");
    await refused("version");
  }, 30_000);

  test("says when ssh is not installed here", async () => {
    await startHub({ PATH: home });
    expect(await add()).toMatchObject({ ok: false, code: "ssh_client" });
  }, 20_000);

  test.skipIf(INSTALLED || process.platform !== "linux")(
    "installs and updates its own copy, only with a matching checksum",
    async () => {
      const release = join(dir, "release");
      const name = `flecten-server-${VERSION}-linux-${process.arch}.tar.gz`;
      await mkdir(join(dir, "pack"));
      await mkdir(release);
      await executable(join(dir, "pack/flecten-agent"), FAKE_AGENT);
      const tar = ["tar", "-czf", join(release, name), "-C", join(dir, "pack"), "."];
      expect(Bun.spawnSync(tar).exitCode).toBe(0);
      const hash = new Bun.CryptoHasher("sha256")
        .update(await Bun.file(join(release, name)).arrayBuffer())
        .digest("hex");
      await writeFile(join(release, "SHA256SUMS.txt"), `${hash}  ${name}\n`);
      await executable(join(dir, "bin/curl"), CURL);
      await startHub();

      // Nothing listens behind the agent of this test, so each attempt ends at the pairing.
      expect(await add(true)).toMatchObject({ ok: false, code: "unreachable" });
      expect(steps()).toContain("installing");
      expect(await log(join(own(), "version"))).toBe(`${VERSION}\n`);
      expect(await log(join(home, "agent.log"))).toContain("host start --profile");
      expect(await log(join(home, "agent.log"))).not.toContain("host restart");

      await writeFile(join(own(), "version"), "0.0.1\n");
      await add(true);
      expect(await log(join(home, "agent.log"))).toContain("host restart");
      expect(await readdir(join(home, ".local/share/flecten"))).toEqual(["agent"]);

      await writeFile(join(own(), "version"), "0.0.1\n");
      await writeFile(join(release, "SHA256SUMS.txt"), `${"0".repeat(64)}  ${name}\n`);
      expect(await add(true)).toMatchObject({ ok: false, code: "ssh_install" });
      expect(await log(join(own(), "version"))).toBe("0.0.1\n");
      expect(await readdir(join(home, ".local/share/flecten"))).toEqual(["agent"]);
    },
    40_000,
  );

  test("suggests the hosts of the ssh configuration", async () => {
    await startHub();
    expect(await command("computers.ssh.hosts")).toMatchObject({ ok: true, hosts: [] });
    const ssh = join(hub.profile, ".ssh");
    await mkdir(join(ssh, "conf.d"), { recursive: true });
    await writeFile(
      join(ssh, "config"),
      "# Host commented\nHost studio alex@box\n  HostName 10.0.0.2\nHost *.lan !bad web-? mini # note\nInclude conf.d/*\nInclude=extra missing\nHost studio\n",
    );
    await writeFile(join(ssh, "conf.d/a"), "Host from-a\n");
    await writeFile(join(dir, "elsewhere"), "Host linked\r\n");
    await symlink(join(dir, "elsewhere"), join(ssh, "conf.d/b"));
    await writeFile(join(ssh, "extra"), 'host "extra"\nInclude extra\n');
    expect(await command("computers.ssh.hosts")).toMatchObject({
      hosts: ["studio", "alex@box", "mini", "from-a", "linked", "extra"],
    });
  }, 20_000);
});
