import { afterEach, expect, test } from "bun:test";
import { spawn } from "node:child_process";
import { once } from "node:events";
import { chmod, mkdtemp, readFile, rm, utimes, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { placeBinary } from "../../scripts/build-agent";

const { agentRestarter } = require("../../scripts/dev-agent.mjs") as {
  agentRestarter(
    profile: string,
    options: { retryMs: number; log: (line: string) => void },
  ): () => Promise<void>;
};

const cleanups: (() => unknown)[] = [];
afterEach(async () => {
  for (const cleanup of cleanups.splice(0).reverse()) await cleanup();
});

async function tempDirectory() {
  const path = await mkdtemp(join(tmpdir(), "flecten-dev-agent-"));
  cleanups.push(() => rm(path, { recursive: true, force: true }));
  return path;
}

/** A daemon of the profile that refuses the first restarts because a task runs. */
async function fakeDaemon({ owned = true, busy = 0 } = {}) {
  const profile = await tempDirectory();
  let generation = 1;
  let restarts = 0;
  const publish = (startedAt: Date) =>
    writeFile(
      join(profile, "flectend.json"),
      JSON.stringify({
        name: "flectend",
        pid: generation,
        url: server.url.origin,
        token: "t".repeat(32),
        protocolVersion: 1,
        version: "0.0.0",
        epoch: `epoch-${generation}`,
        startedAt: startedAt.toISOString(),
        owned,
      }),
    );
  const server = Bun.serve({
    hostname: "127.0.0.1",
    port: 0,
    async fetch(request) {
      if (new URL(request.url).pathname === "/v1/hello")
        return Response.json({ protocolVersion: 1, version: "0.0.0" });
      restarts += 1;
      if (restarts <= busy) return Response.json({ code: "command_refused" }, { status: 409 });
      generation += 1;
      await publish(new Date());
      return Response.json({ ok: true }, { status: 202 });
    },
  });
  cleanups.push(() => server.stop(true));
  await publish(new Date(Date.now() - 60_000));
  return { profile, restarts: () => restarts };
}

test("a new build waits for the running task, then replaces the agent once", async () => {
  const daemon = await fakeDaemon({ busy: 2 });
  const log: string[] = [];
  const restart = agentRestarter(daemon.profile, { retryMs: 5, log: (line) => log.push(line) });
  await restart();
  expect(daemon.restarts()).toBe(3);
  expect(log).toEqual([
    "[dev] The agent is busy. It restarts as soon as it is idle.",
    "[dev] The agent runs the new build.",
  ]);
});

test("the background service of an installed app is left alone", async () => {
  const daemon = await fakeDaemon({ owned: false });
  const log: string[] = [];
  await agentRestarter(daemon.profile, { retryMs: 5, log: (line) => log.push(line) })();
  expect(daemon.restarts()).toBe(0);
  expect(log.join()).toContain("background service");
});

test.skipIf(process.platform === "win32")(
  "a build takes the place of a running program and an equal one changes nothing",
  async () => {
    const folder = await tempDirectory();
    const [built, placed] = [join(folder, "built"), join(folder, "placed")];
    await writeFile(built, await readFile("/bin/sh"));
    await chmod(built, 0o755);
    expect(await placeBinary(built, placed)).toBe(true);
    expect(await placeBinary(built, placed)).toBe(false);

    const running = spawn(placed, ["-c", "read line; echo $line"]);
    cleanups.push(() => running.kill());
    await once(running, "spawn");
    await writeFile(built, "#!/bin/sh\necho new\n");
    await utimes(built, new Date(), new Date(Date.now() + 5_000));
    expect(await placeBinary(built, placed)).toBe(true);
    expect(await new Response(Bun.spawn([placed]).stdout).text()).toBe("new\n");
    running.stdin.end("still here\n");
    const [output] = await once(running.stdout, "data");
    expect(String(output)).toBe("still here\n");
  },
);
