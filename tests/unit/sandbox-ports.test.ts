import { afterEach, expect, test } from "bun:test";
import { existsSync } from "node:fs";
import { mkdtemp, rm, writeFile } from "node:fs/promises";
import { createServer, type Server } from "node:net";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { blockUsable, leasePorts, PORT_BLOCK, releasePorts } from "../../src/sandbox/ports";

const dirs: string[] = [];
const servers: Server[] = [];

afterEach(async () => {
  await Promise.all(
    servers.splice(0).map((server) => new Promise((done) => server.close(() => done(undefined)))),
  );
  await Promise.all(dirs.splice(0).map((dir) => rm(dir, { recursive: true, force: true })));
});

async function leases(): Promise<string> {
  const dir = await mkdtemp(join(tmpdir(), "flecten-ports-"));
  dirs.push(dir);
  return dir;
}

function occupy(port: number): Promise<void> {
  return new Promise((done, fail) => {
    const server = createServer();
    servers.push(server);
    server.once("error", fail);
    server.listen(port, "127.0.0.1", () => done());
  });
}

async function deadPid(): Promise<number> {
  const child = Bun.spawn([process.execPath, "-e", ""]);
  await child.exited;
  return child.pid;
}

test("a block never holds a port that browsers refuse", () => {
  expect(blockUsable(4000)).toBe(true);
  for (const blocked of [4045, 6000, 6667, 6697, 10_080]) {
    expect(blockUsable(blocked - (blocked % PORT_BLOCK))).toBe(false);
  }
});

test("owners never share a block, and an owner keeps its own", async () => {
  const dir = await leases();

  const first = await leasePorts(dir, "sb_first");
  const second = await leasePorts(dir, "sb_second");

  expect(first).not.toBe(second);
  expect(first % PORT_BLOCK).toBe(0);
  expect(await leasePorts(dir, "sb_first")).toBe(first);
  await releasePorts(dir, first);
  expect(existsSync(join(dir, String(first)))).toBe(false);
  expect(existsSync(join(dir, String(second)))).toBe(true);
});

test("a block with a busy port is passed over and its lease is given back", async () => {
  const dir = await leases();
  const wanted = await leasePorts(dir, "sb_busy");
  await releasePorts(dir, wanted);
  await occupy(wanted + 3);

  const got = await leasePorts(dir, "sb_busy");

  expect(got).not.toBe(wanted);
  expect(existsSync(join(dir, String(wanted)))).toBe(false);
});

test("the lease of a process that is gone is free; a live or half-written one is not", async () => {
  const dir = await leases();
  const wanted = await leasePorts(dir, "sb_stale");
  const file = join(dir, String(wanted));

  await writeFile(file, JSON.stringify({ owner: "sb_other", pid: await deadPid() }));
  expect(await leasePorts(dir, "sb_stale")).toBe(wanted);

  await writeFile(file, JSON.stringify({ owner: "sb_other", pid: process.pid }));
  expect(await leasePorts(dir, "sb_stale")).not.toBe(wanted);

  await writeFile(file, "");
  expect(await leasePorts(dir, "sb_late")).not.toBe(wanted);
});
