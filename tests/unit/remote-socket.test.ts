import { afterAll, beforeAll, expect, test } from "bun:test";
import { connect } from "../../ui/src/lib/remote/socket";
import { remote } from "../../ui/src/lib/remote/state.svelte";
import type { AgentEvent } from "../../ui/src/lib/types";

const session = {
  device: {
    id: "d",
    label: "phone",
    createdAt: "",
    lastSeenAt: "",
    online: true,
    push: false,
    kind: "phone",
  },
  daemon: { version: "1", protocolVersion: 1, epoch: "e1" },
  vapidPublicKey: null,
};
const sockets: FakeSocket[] = [];
class FakeSocket {
  static OPEN = 1;
  readyState = 1;
  sent: { command: { type: string; requestId?: string }; again?: true }[] = [];
  onopen?: () => void;
  onclose?: () => void;
  onmessage?: (event: { data: string }) => void;
  constructor() {
    sockets.push(this);
  }
  send(data: string) {
    const frame = JSON.parse(data);
    if (frame.command) this.sent.push(frame);
  }
  close() {}
  say(message: object) {
    this.onmessage?.({ data: JSON.stringify({ message }) });
  }
  hello(resumed: boolean) {
    this.say({ type: "stream.hello", epoch: "e1", cursor: 0, resumed });
  }
}

const names = ["WebSocket", "window", "document", "location", "fetch"] as const;
const real = new Map(names.map((name) => [name, Reflect.get(globalThis, name)]));
const listeners = new Map<string, () => void>();
beforeAll(() => {
  const events = {
    addEventListener: (name: string, listener: () => void) => listeners.set(name, listener),
    removeEventListener: () => {},
  };
  Object.assign(globalThis, {
    WebSocket: FakeSocket,
    window: events,
    document: { ...events, hidden: false, documentElement: {} },
    location: { href: "http://daemon.test/", protocol: "http:" },
    fetch: async () => Response.json(session),
  });
  remote.session = session as unknown as typeof remote.session;
});
afterAll(() => {
  for (const [name, value] of real) Reflect.set(globalThis, name, value);
  remote.session = null;
});

async function reconnected() {
  const before = sockets.length;
  listeners.get("online")?.();
  while (sockets.length === before) await Bun.sleep(1);
  return sockets.at(-1) as FakeSocket;
}

test("a command waits for its reply and is repeated with a mark until then", async () => {
  const events: AgentEvent[] = [];
  const workspace = { id: "w", cwd: "/p", projectless: false, state: "running", bootCursor: 0 };
  const link = connect(
    workspace,
    "web-test",
    (event) => events.push(event),
    () => {},
  );
  // Sent while the socket is still on its way: it leaves at the hello, unmarked.
  link.send({ type: "sessions.list", requestId: "early" });
  const first = sockets.at(-1) as FakeSocket;
  first.hello(false);
  link.send({ type: "files.list", requestId: "answered" });
  link.send({ type: "commands.list", requestId: "given-up" });
  first.say({ type: "response", requestId: "answered", ok: true });
  link.forget("given-up");
  expect(first.sent.map((frame) => [frame.command.requestId, frame.again])).toEqual([
    ["early", undefined],
    ["answered", undefined],
    ["given-up", undefined],
  ]);

  const second = await reconnected();
  link.send({ type: "settings.get", requestId: "offline" });
  second.hello(true);
  expect(second.sent.map((frame) => [frame.command.requestId, frame.again])).toEqual([
    ["early", true],
    ["offline", undefined],
  ]);

  // The daemon forgot the stream: nothing is repeated, and each caller hears of it first.
  const third = await reconnected();
  events.length = 0;
  third.hello(false);
  expect(third.sent).toEqual([]);
  expect(events.map((event) => event.type)).toEqual(["response", "response", "agent.exit"]);
  expect(events.slice(0, 2)).toMatchObject([
    { requestId: "early", ok: false },
    { requestId: "offline", ok: false },
  ]);
  link.close();
});
