import { createServer, type Server, type Socket } from "node:net";
import { z } from "zod";
import { ComputerIdSchema } from "../../shared/computers";
import type { WireCommand } from "../daemon/command-check";
import type { Connection } from "./connection";
import { type ListeningPort, ListeningPortSchema } from "./port-list";
import { pipe } from "./port-pipe";
import { PortSchema } from "./ports";

const OPEN_MS = 15_000;
const Listed = z.object({ ports: ListeningPortSchema.array().max(500) });
const Id = z.object({ id: ComputerIdSchema });
const Target = Id.extend({ port: PortSchema });

interface Forward {
  computer: string;
  port: number;
  local: number;
  server: Server;
  sockets: Set<Socket>;
}

function listen(server: Server, port: number): Promise<number> {
  return new Promise((resolve, reject) => {
    server.once("error", reject);
    server.listen(port, "127.0.0.1", () => {
      server.off("error", reject);
      const address = server.address();
      if (address && typeof address === "object") resolve(address.port);
      else reject(new Error("The port did not open."));
    });
  });
}

/** One local connection into one WebSocket to the other computer. Fails at once while it is away. */
function carry(connection: Connection, port: number, tcp: Socket) {
  tcp.on("error", () => undefined);
  let socket: ReturnType<Connection["socket"]>;
  try {
    socket = connection.socket(`/api/computer/ports/${port}`);
  } catch {
    return void tcp.destroy();
  }
  socket.binaryType = "arraybuffer";
  const timer = setTimeout(() => socket.terminate(), OPEN_MS);
  const unsubscribe = connection.onDown(() => socket.terminate());
  let link: ReturnType<typeof pipe> | undefined;
  socket.addEventListener("open", () => {
    clearTimeout(timer);
    link = pipe(tcp, {
      send: (data) => {
        if (socket.readyState === WebSocket.OPEN) socket.send(data);
      },
      close: () => socket.close(1000),
    });
  });
  socket.addEventListener("message", (event) => {
    link?.message(
      typeof event.data === "string" ? event.data : new Uint8Array(event.data as ArrayBuffer),
    );
  });
  socket.addEventListener("close", () => {
    clearTimeout(timer);
    unsubscribe();
    if (link) link.closed();
    else tcp.destroy();
  });
  tcp.once("close", () => socket.close(1000));
}

/** Ports of other computers opened here. Only ever listens on loopback. */
export class Forwards {
  readonly #open = new Map<string, Promise<Forward>>();
  readonly #listening = new Map<string, Forward>();

  /** The `computers.ports*` commands. */
  commands(connection: (id: string) => Connection) {
    return {
      "computers.ports": async (command: WireCommand) => ({
        ports: await this.list(connection(Id.parse(command).id)),
      }),
      "computers.ports.open": async (command: WireCommand) => {
        const { id, port } = Target.parse(command);
        return { local: await this.open(connection(id), port) };
      },
      "computers.ports.close": async (command: WireCommand) => {
        const { id, port } = Target.parse(command);
        await this.close(id, port);
        return {};
      },
    };
  }

  /** The list of the other computer, with `local` on the ports that are open here. */
  async list(connection: Connection): Promise<(ListeningPort & { local?: number })[]> {
    const { id } = connection.saved;
    const mine = [...this.#listening.values()].filter((forward) => forward.computer === id);
    let ports: ListeningPort[] = [];
    try {
      const response = await connection.call("GET", "/api/computer/ports");
      if (!response.ok) throw new Error(`The computer answered ${response.status}.`);
      ports = Listed.parse(await response.json()).ports;
    } catch (error) {
      // Open forwards stay listed while the computer is away.
      if (!mine.length) throw error;
    }
    const found = new Map<number, ListeningPort & { local?: number }>(
      ports.map((entry) => [entry.port, entry]),
    );
    for (const { port, local } of mine)
      found.set(port, { ...(found.get(port) ?? { port, program: null, cwd: null }), local });
    return [...found.values()].sort((left, right) => left.port - right.port);
  }

  async open(connection: Connection, port: number): Promise<number> {
    const { id } = connection.saved;
    const key = `${id}:${port}`;
    let opening = this.#open.get(key);
    if (!opening) {
      opening = this.#start(connection, port, key);
      this.#open.set(key, opening);
      opening.catch(() => this.#open.delete(key));
    }
    return (await opening).local;
  }

  async #start(connection: Connection, port: number, key: string): Promise<Forward> {
    const sockets = new Set<Socket>();
    const server = createServer({ allowHalfOpen: true, pauseOnConnect: true }, (tcp) => {
      sockets.add(tcp);
      tcp.once("close", () => sockets.delete(tcp));
      carry(connection, port, tcp);
    });
    // The same number when this computer has it free, so that links in the page keep working.
    const local = await listen(server, port).catch(() => listen(server, 0));
    const forward = { computer: connection.saved.id, port, local, server, sockets };
    this.#listening.set(key, forward);
    return forward;
  }

  async close(computer: string, port?: number) {
    for (const [key, opening] of this.#open) {
      const forward = await opening.catch(() => undefined);
      if (!forward || forward.computer !== computer) continue;
      if (port !== undefined && forward.port !== port) continue;
      this.#open.delete(key);
      this.#listening.delete(key);
      forward.server.close();
      for (const tcp of forward.sockets) tcp.destroy();
    }
  }

  async stop() {
    for (const forward of [...this.#listening.values()]) await this.close(forward.computer);
  }
}
