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

test("serves the VR index and relays share frames until a paired device is revoked", async () => {
  const profile = await tempDirectory("flecten-share-");
  const uiDir = join(profile, "ui");
  await Bun.write(join(uiDir, "index.html"), "Home", { createPath: true });
  await Bun.write(join(uiDir, "vr/index.html"), "VR", { createPath: true });
  await Bun.write(join(uiDir, "vr/runtime.wasm"), "wasm");
  await Bun.write(join(uiDir, "vr/runtime.onnx"), "onnx");
  await Bun.write(join(uiDir, "vr/runtime.mjs"), "mjs");
  const probe = Bun.serve({ port: 0, hostname: "127.0.0.1", fetch: () => new Response(null) });
  const port = probe.port;
  await probe.stop(true);
  await Bun.write(join(profile, "remote/config.json"), JSON.stringify({ enabled: true, port }), {
    createPath: true,
  });
  const { daemon } = await testDaemon({ profile, port: 0, env: { FLECTEN_UI_DIR: uiDir } });
  const origin = `http://127.0.0.1:${port}`;
  const api = `${origin}/api`;
  const admin = `${daemon.record.url}/v1/remote`;
  const headers = { authorization: `Bearer ${daemon.record.token}` };
  const redirect = await fetch(`${origin}/vr`, { redirect: "manual" });
  expect(redirect.status).toBe(308);
  expect(redirect.headers.get("location")).toBe("/vr/");
  expect(await (await fetch(`${origin}/vr/`)).text()).toBe("VR");
  for (const [extension, contentType] of [
    ["wasm", "application/wasm"],
    ["onnx", "application/octet-stream"],
    ["mjs", "text/javascript"],
  ] as const)
    expect(
      (await fetch(`${origin}/vr/runtime.${extension}`)).headers.get("content-type"),
    ).toStartWith(contentType);
  expect((await fetch(`${api}/share`)).status).toBe(401);
  const HeaderSocket = WebSocket as unknown as new (
    url: string,
    options: { headers: Record<string, string> },
  ) => WebSocket;
  async function pairedSocket() {
    const pairing = await fetch(`${admin}/pairings`, { method: "POST", headers });
    const { code } = RemotePairingSchema.parse(await pairing.json());
    const response = await fetch(`${api}/pair`, {
      method: "POST",
      headers: { origin, "content-type": "application/json" },
      body: JSON.stringify({ code }),
    });
    const cookie = response.headers.get("set-cookie")?.split(";")[0] ?? "";
    const { device } = RemoteSessionSchema.parse(
      await (await fetch(`${api}/session`, { headers: { cookie } })).json(),
    );
    const ws = new HeaderSocket(`ws://127.0.0.1:${port}/api/share`, {
      headers: { origin, cookie },
    });
    const frames: string[] = [];
    ws.onmessage = (event) => frames.push(String(event.data));
    return { ws, frames, id: device.id };
  }
  const left = await pairedSocket();
  const right = await pairedSocket();
  try {
    const peers = (count: number) => JSON.stringify({ type: "peers", count });
    await waitFor(() => left.frames.at(-1) === peers(2) && right.frames.at(-1) === peers(2));
    const signal = JSON.stringify({ type: "offer", sdp: "test" });
    left.ws.send(signal);
    await waitFor(() => right.frames.at(-1) === signal);
    expect(left.frames).not.toContain(signal);
    expect(
      (await fetch(`${admin}/devices/${right.id}`, { method: "DELETE", headers })).status,
    ).toBe(200);
    await waitFor(
      () => right.ws.readyState === WebSocket.CLOSED && left.frames.at(-1) === peers(1),
    );
  } finally {
    left.ws.close();
    right.ws.close();
  }
});
