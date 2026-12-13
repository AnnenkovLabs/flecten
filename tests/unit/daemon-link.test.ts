import { describe, expect, test } from "bun:test";

interface Link {
  send(command: Record<string, unknown>): void;
  close(): void;
}

const { connectWorkspace } = require("../../shell/daemon-link.mjs") as {
  connectWorkspace(options: {
    record: { url: string; token: string; epoch: string };
    workspaceId: string;
    clientId: string;
    from?: number;
    onMessage(message: Record<string, unknown>): void;
    onInvalid(): void;
    onGap(): void;
    onLost(reason: string): void;
    log?(line: string): void;
    WebSocketImpl?: new (url: string, protocols: string[]) => unknown;
  }): Link;
};

/** A socket the test drives by hand: what the link sent, and frames or a drop on demand. */
class ScriptedSocket {
  readonly sent: string[] = [];
  closedWith: number | undefined;
  onmessage: ((event: { data: unknown }) => void) | null = null;
  onclose: (() => void) | null = null;
  onerror: (() => void) | null = null;

  constructor(
    readonly url: string,
    readonly protocols: string[],
  ) {}

  send(line: string): void {
    this.sent.push(line);
  }

  close(code?: number): void {
    this.closedWith = code;
  }

  frame(value: unknown): void {
    this.onmessage?.({ data: typeof value === "string" ? value : JSON.stringify(value) });
  }

  hello(fields: Record<string, unknown>): void {
    this.frame({ message: { type: "stream.hello", protocolVersion: 1, ...fields } });
  }

  drop(): void {
    this.onclose?.();
  }
}

const RECORD = { url: "http://127.0.0.1:4100", token: "secret-token", epoch: "e1" };

function link(options: { from?: number } = {}) {
  const sockets: ScriptedSocket[] = [];
  const seen = {
    messages: [] as Array<Record<string, unknown>>,
    invalid: 0,
    gaps: 0,
    lost: [] as string[],
    logs: [] as string[],
  };
  class Socket extends ScriptedSocket {
    constructor(url: string, protocols: string[]) {
      super(url, protocols);
      sockets.push(this);
    }
  }
  const connection = connectWorkspace({
    record: RECORD,
    workspaceId: "ws_1",
    clientId: "app-1",
    ...(options.from === undefined ? {} : { from: options.from }),
    onMessage: (message) => {
      seen.messages.push(message);
    },
    onInvalid: () => {
      seen.invalid += 1;
    },
    onGap: () => {
      seen.gaps += 1;
    },
    onLost: (reason) => {
      seen.lost.push(reason);
    },
    log: (line) => {
      seen.logs.push(line);
    },
    WebSocketImpl: Socket,
  });
  const socket = (index: number): ScriptedSocket => {
    const found = sockets[index];
    if (found === undefined) throw new Error(`socket ${index} was never opened`);
    return found;
  };
  return { connection, sockets, socket, seen };
}

function after(socket: ScriptedSocket): string | null {
  return new URL(socket.url).searchParams.get("after");
}

describe("shell link to a daemon workspace", () => {
  test("sends the token as a subprotocol, never in the address", () => {
    const { socket } = link();
    expect(socket(0).url).toBe("ws://127.0.0.1:4100/v1/workspaces/ws_1/socket?client=app-1");
    expect(socket(0).protocols).toEqual(["flecten.v1", "flecten.bearer.secret-token"]);
  });

  test("holds commands until the daemon says hello, then passes messages through", () => {
    const { connection, socket, seen } = link();
    connection.send({ type: "hello" });
    expect(socket(0).sent).toEqual([]);

    socket(0).hello({ epoch: "e1", cursor: 7, resumed: false });
    expect(socket(0).sent).toEqual(['{"command":{"type":"hello"}}']);
    connection.send({ type: "status", requestId: "r1" });
    expect(socket(0).sent).toHaveLength(2);

    socket(0).frame({ cursor: 8, message: { type: "status", cwd: "/work" } });
    expect(seen.messages).toEqual([{ type: "status", cwd: "/work" }]);
  });

  test("starts reading after the cursor it was given", () => {
    const { socket, seen } = link({ from: 40 });
    expect(after(socket(0))).toBe("e1-40");
    socket(0).hello({ epoch: "e1", cursor: 42, resumed: true });
    socket(0).frame({ cursor: 41, message: { type: "status" } });
    socket(0).drop();
    expect(after(socket(1))).toBe("e1-41");
    expect(seen.gaps).toBe(0);
  });

  test("reconnects from its last cursor and reports nothing when the daemon resumes", () => {
    const { connection, sockets, socket, seen } = link();
    socket(0).hello({ epoch: "e1", cursor: 7, resumed: false });
    socket(0).frame({ cursor: 9, message: { type: "message.delta", text: "a" } });
    socket(0).drop();

    expect(sockets).toHaveLength(2);
    expect(after(socket(1))).toBe("e1-9");
    connection.send({ type: "status" });
    expect(socket(1).sent).toEqual([]);
    socket(1).hello({ epoch: "e1", cursor: 11, resumed: true });
    socket(1).frame({ cursor: 10, message: { type: "message.delta", text: "b" } });

    expect(socket(1).sent).toEqual(['{"command":{"type":"status"}}']);
    expect(seen.messages.map((message) => message.text)).toEqual(["a", "b"]);
    expect([seen.gaps, seen.lost]).toEqual([0, []]);

    // A resumed connection may drop again and resume again.
    socket(1).drop();
    expect(after(socket(2))).toBe("e1-10");
  });

  test("says so when the daemon cannot continue the stream", () => {
    const { connection, socket, seen } = link();
    socket(0).hello({ epoch: "e1", cursor: 7, resumed: false });
    socket(0).drop();
    connection.send({ type: "run", prompt: "cannot replay" });
    connection.send({ type: "approval.respond", decision: "allow_once" });
    socket(1).hello({ epoch: "e2", cursor: 3, resumed: false, reason: "epoch_changed" });
    expect(seen.gaps).toBe(1);
    expect(socket(1).sent).toEqual([]);

    socket(1).drop();
    expect(after(socket(2))).toBe("e2-3");
  });

  test("gives up when a connection never opens or a reconnect fails", () => {
    const never = link();
    never.socket(0).drop();
    expect(never.sockets).toHaveLength(1);
    expect(never.seen.lost).toEqual(["the connection to the core was lost"]);

    const twice = link();
    twice.socket(0).hello({ epoch: "e1", cursor: 1, resumed: false });
    twice.socket(0).drop();
    twice.socket(1).drop();
    expect(twice.sockets).toHaveLength(2);
    expect(twice.seen.lost).toHaveLength(1);
  });

  test("reports frames it cannot read and logs stream errors", () => {
    const { socket, seen } = link();
    socket(0).hello({ epoch: "e1", cursor: 1, resumed: false });
    socket(0).frame("not json");
    socket(0).frame({ message: ["not", "an", "object"] });
    socket(0).frame({ cursor: 2 });
    socket(0).onmessage?.({ data: new Uint8Array([1, 2, 3]) });
    socket(0).frame({ message: { type: "stream.error", code: "invalid_frame", message: "bad" } });

    expect(seen.invalid).toBe(3);
    expect(seen.logs).toEqual(["flectend: bad"]);
    expect(seen.messages).toEqual([]);
  });

  test("closing lets go on purpose and silences the link", () => {
    const { connection, sockets, socket, seen } = link();
    socket(0).hello({ epoch: "e1", cursor: 1, resumed: false });
    connection.close();
    expect(socket(0).closedWith).toBe(1000);

    socket(0).drop();
    socket(0).frame({ cursor: 2, message: { type: "status" } });
    connection.close();
    expect(sockets).toHaveLength(1);
    expect([seen.lost, seen.messages]).toEqual([[], []]);
  });
});
