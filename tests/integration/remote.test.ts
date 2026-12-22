import { afterEach, expect, test } from "bun:test";
import { realpath } from "node:fs/promises";
import { join } from "node:path";
import { selectProject } from "../../shared/project-index.cjs";
import { RemotePairingSchema, RemoteSessionSchema } from "../../shared/remote";
import { WorkspaceReplySchema } from "../../src/daemon/schema";
import { cleanupDaemons, tempDirectory, testDaemon, waitFor } from "../helpers/daemon";

afterEach(cleanupDaemons);

test("pair a browser, reach a saved workspace and revoke its live socket", async () => {
  const profile = await tempDirectory("flecten-remote-");
  const cwd = await realpath(await tempDirectory("flecten-project-"));
  selectProject(profile, cwd);
  const probe = Bun.serve({ port: 0, hostname: "127.0.0.1", fetch: () => new Response(null) });
  const port = probe.port;
  await probe.stop(true);
  await Bun.write(join(profile, "remote/config.json"), JSON.stringify({ enabled: true, port }), {
    createPath: true,
  });
  const { daemon } = await testDaemon({ profile, port: 0 });
  const origin = `http://127.0.0.1:${port}`;
  const api = `${origin}/api`;
  const admin = `${daemon.record.url}/v1/remote`;
  const headers = { authorization: `Bearer ${daemon.record.token}` };
  const pairing = await fetch(`${admin}/pairings`, { method: "POST", headers });
  const { code } = RemotePairingSchema.parse(await pairing.json());
  const post = (path: string, body: unknown, cookie = "", source = origin) =>
    fetch(api + path, {
      method: "POST",
      headers: { "content-type": "application/json", origin: source, cookie },
      body: JSON.stringify(body),
    });
  expect((await post("/pair", { code: "wrong" })).status).toBe(401);
  const paired = await post("/pair", { code });
  expect(paired.status).toBe(200);
  const cookie = paired.headers.get("set-cookie")?.split(";")[0] ?? "";
  expect(cookie).toStartWith("flecten_device=dev_");
  expect((await fetch(`${api}/session`)).status).toBe(401);
  const session = await fetch(`${api}/session`, { headers: { cookie } });
  const { device } = RemoteSessionSchema.parse(await session.json());
  expect(device.current).toBe(true);
  expect((await post("/workspaces", { cwd }, cookie, "https://foreign.example")).status).toBe(403);
  const opened = await post("/workspaces", { cwd }, cookie);
  const { workspace } = WorkspaceReplySchema.parse(await opened.json());
  const HeaderSocket = WebSocket as unknown as new (
    url: string,
    options: { headers: Record<string, string> },
  ) => WebSocket;
  const ws = new HeaderSocket(`ws://127.0.0.1:${port}/api/workspaces/${workspace.id}/socket`, {
    headers: { origin, cookie, "sec-websocket-protocol": "flecten.v1" },
  });
  const messages: Record<string, unknown>[] = [];
  ws.onmessage = (event) => messages.push(JSON.parse(String(event.data)).message);
  await waitFor(() => messages[0]?.type === "stream.hello");
  ws.send(JSON.stringify({ command: { type: "hello", requestId: "browser" } }));
  await waitFor(() =>
    messages.some(
      (message) =>
        message.type === "response" && message.requestId === "browser" && message.ok === true,
    ),
  );
  expect((await fetch(`${admin}/devices/${device.id}`, { method: "DELETE", headers })).status).toBe(
    200,
  );
  await waitFor(() => ws.readyState === WebSocket.CLOSED);
});
