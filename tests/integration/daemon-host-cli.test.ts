import { afterEach, describe, expect, test } from "bun:test";
import { writeFile } from "node:fs/promises";
import { join } from "node:path";
import { readDaemonRecord } from "../../shared/daemon-protocol.cjs";
import { agentEnv, readLines, spawnAgent } from "../helpers/agent-process";
import { runningWorkspace, tempDirectory, waitFor } from "../helpers/daemon-client";
import { cleanupHosts, hostCli as run, startHost } from "../helpers/host";

afterEach(cleanupHosts);

const scriptedHost = () => startHost({ runtime: "fake-runtime" });

describe("flecten host start, status and stop", () => {
  test("announces where it listens without the secret, answers status, and stops", async () => {
    const cwd = await tempDirectory("flecten-host-cwd-");
    const { child, out, profile, record } = await startHost({ args: ["--port", "0"] });
    expect(out.map((line) => JSON.parse(line))).toEqual([
      { type: "daemon.ready", name: "flectend", pid: child.pid, url: record.url, profile },
    ]);
    expect(out.join()).not.toContain(record.token);
    expect(record.owned).toBe(false);
    // Only a daemon that belongs to its starter ends with its input.
    child.stdin.end();

    const status = await run(profile, cwd, "status");
    expect(status.code).toBe(0);
    expect(status.out).toContain(`pid ${child.pid} at ${record.url}`);
    expect(status.out).toContain("retain always\nno open workspaces\n");
    const json = await run(profile, cwd, "status", "--json");
    expect(JSON.parse(json.out)).toMatchObject({
      name: "flectend",
      protocolVersion: 1,
      owned: false,
      retain: "always",
      url: record.url,
      workspaces: [],
    });
    expect(json.out).not.toContain(record.token);

    const second = await run(profile, cwd, "start");
    expect(second.code).toBe(1);
    expect(second.err).toContain("already serves this profile");

    const stopped = await run(profile, cwd, "stop");
    expect([stopped.code, stopped.out]).toEqual([0, "flectend stopped\n"]);
    expect(await child.exited).toBe(0);
    expect(readDaemonRecord(profile)).toBeNull();
  });

  test("restarts into fresh processes without changing the lifetime of the original starter", async () => {
    const cwd = await tempDirectory("flecten-restart-cwd-");
    const { child, profile } = await startHost({ args: ["--owned", "--retain", "always"] });
    for (let pass = 0; pass < 2; pass++) {
      const before = readDaemonRecord(profile);
      const result = await run(profile, cwd, "restart");
      expect([result.code, result.err]).toEqual([0, ""]);
      const after = readDaemonRecord(profile);
      expect(after?.owned).toBe(true);
      expect(after?.pid).not.toBe(before?.pid);
      expect(after?.epoch).not.toBe(before?.epoch);
      expect(after?.token).not.toBe(before?.token);
      expect(result.out).toBe(`flectend restarted (pid ${after?.pid})\n`);
      const status = await run(profile, cwd, "status", "--json");
      expect(JSON.parse(status.out)).toMatchObject({ owned: true, retain: "always" });
    }
    child.stdin.end();
    expect(await child.exited).toBe(0);
    expect(readDaemonRecord(profile)).toBeNull();
  });

  test.skipIf(process.platform === "win32")(
    "the starter tells the signal that ended a restarted host",
    async () => {
      const cwd = await tempDirectory("flecten-killed-cwd-");
      const { child, profile } = await startHost();
      expect((await run(profile, cwd, "restart")).code).toBe(0);
      process.kill(readDaemonRecord(profile)?.pid ?? child.pid, "SIGKILL");
      expect(await child.exited).toBe(128 + 9);
    },
  );

  test("an owned host lives while its starter does, and --profile overrides the environment", async () => {
    const cwd = await tempDirectory("flecten-host-cwd-");
    const { child, profile, record } = await startHost({
      args: ["--owned", "--retain", "always"],
      env: { FLECTEN_PROFILE: await tempDirectory("flecten-host-unused-") },
    });
    expect(record.owned).toBe(true);
    const status = await run(profile, cwd, "status");
    expect(status.out).toContain("retain always, owned by its starter");

    child.stdin.end();
    expect(await child.exited).toBe(0);
    expect(readDaemonRecord(profile)).toBeNull();
    const after = await run(profile, cwd, "status");
    expect([after.code, after.err]).toEqual([1, "flectend is not running for this profile\n"]);
  });
});

describe("flecten host send, tail and close", () => {
  test("send opens the folder, prints the response and reports a failure by exit code", async () => {
    const { client, profile } = await scriptedHost();
    const cwd = await tempDirectory("flecten-host-send-");
    const sent = await run(profile, cwd, "send", '{"type":"status","text":"hi"}');
    expect(sent.code).toBe(0);
    expect(JSON.parse(sent.out)).toMatchObject({ type: "response", ok: true, text: "hi" });

    const elsewhere = await tempDirectory("flecten-host-elsewhere-");
    const other = await run(profile, cwd, "send", '{"type":"status"}', "--cwd", elsewhere);
    expect(other.code).toBe(0);
    expect(await client.workspaces()).toHaveLength(2);

    const locked = await tempDirectory("flecten-host-locked-");
    await writeFile(join(locked, "locked.flag"), "");
    const refused = await run(profile, locked, "send", '{"type":"modules.list"}');
    expect(refused.code).toBe(1);
    expect(refused.err.length).toBeGreaterThan(0);
  });

  test("tail prints the stream as JSON lines until it is interrupted", async () => {
    const { client, profile } = await scriptedHost();
    const cwd = await tempDirectory("flecten-host-tail-");
    const { id } = await runningWorkspace(client, cwd);
    const env = agentEnv(profile, { FLECTEN_PROFILE: profile });
    const tail = spawnAgent(["host", "tail"], { cwd, env });
    const out: string[] = [];
    void readLines(tail.stdout, (line) => out.push(line));

    await waitFor(() => out.join().includes("stream.hello"));
    await client.send(id, { type: "status", fake: "emit", text: "line", count: 2 });
    await waitFor(() => out.join().includes("line-1"));
    tail.kill("SIGINT");
    await tail.exited;

    const lines = out.map((line) => JSON.parse(line) as Record<string, unknown>);
    expect(lines.map((line) => line.text ?? line.type)).toEqual([
      "stream.hello",
      "line-0",
      "line-1",
    ]);
  });

  test("close stops one workspace and says when the folder is not open", async () => {
    const { client, profile } = await scriptedHost();
    const cwd = await tempDirectory("flecten-host-close-");
    const { id } = await runningWorkspace(client, cwd);
    const closed = await run(profile, cwd, "close");
    expect([closed.code, closed.out]).toEqual([0, `closed ${id}\n`]);
    expect(await client.workspaces()).toEqual([]);

    const again = await run(profile, cwd, "close");
    expect(again.code).toBe(1);
    expect(again.err).toContain("is not open");
  });
});

describe("flecten host usage", () => {
  test("prints help, and exits with 2 on a command line it cannot read", async () => {
    const { profile } = await scriptedHost();
    const cwd = await tempDirectory("flecten-host-usage-");
    const none = await run(profile, cwd);
    expect(none.code).toBe(2);
    expect(none.out).toContain("flecten host start");
    expect((await run(profile, cwd, "--help")).code).toBe(0);

    const cases: Array<[string[], string]> = [
      [["unknown"], "Unknown host command: unknown"],
      [["status", "--verbose"], "Unknown option: --verbose"],
      [["status", "--profile"], "Missing value for --profile"],
      [["start", "--port", "70000"], "Invalid --port"],
      [["start", "--retain", "sometimes"], "Invalid --retain"],
      [["send"], "send needs a command"],
      [["send", "{broken"], "not valid JSON"],
      [["send", "[]"], "must be a JSON object"],
    ];
    for (const [argv, message] of cases) {
      const result = await run(profile, cwd, ...argv);
      expect([argv, result.code]).toEqual([argv, 2]);
      expect(result.err).toContain(message);
    }
  });
});
