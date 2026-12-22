import { afterEach, expect, test } from "bun:test";
import { existsSync } from "node:fs";
import { join } from "node:path";
import { LinesStateSchema } from "../../shared/lines";
import {
  cleanupDaemons,
  openSocket,
  runningWorkspace,
  tempDirectory,
  testDaemon,
  waitFor,
} from "../helpers/daemon";

afterEach(cleanupDaemons);

test("lines.state on a profile that never used Lines is empty and opens no Lines home", async () => {
  const profile = await tempDirectory("flecten-idle-profile-");
  const { daemon, client } = await testDaemon({
    profile,
    port: 0,
    env: { PATH: process.env.PATH, HOME: profile, FLECTEN_TELEMETRY: "0" },
  });
  const project = await tempDirectory("flecten-idle-project-");
  const workspace = await runningWorkspace(client, project);
  const socket = await openSocket(daemon.record, workspace.id);
  socket.send({ type: "lines.state", requestId: "state-1" });
  const reply = await socket.next((frame) => frame.message.requestId === "state-1");
  expect(reply.message).toMatchObject({ type: "response", ok: true, lines: [], paused: false });
  expect(LinesStateSchema.safeParse(reply.message).success).toBe(true);
  expect(existsSync(join(profile, "lines"))).toBe(false);
  expect((await client.workspaces()).some((item) => item.lines)).toBe(false);
  // Any other Lines command opens the home as before.
  socket.send({ type: "lines.pause", requestId: "pause-1" });
  await waitFor(() => existsSync(join(profile, "lines")));
});
