import { randomBytes } from "node:crypto";
import { z } from "zod";
import type { ComputerStep } from "../../shared/computers";
import { DaemonError } from "../daemon/problem";
import { computersStep } from "../daemon/wire";
import type { Connection } from "./connection";
import { pairAt, peerAddress, refusal } from "./pairing";
import { openTunnel, prepareSsh } from "./ssh";
import type { SavedComputer } from "./store";

const SSH_MS = 590_000;

export const Host = z
  .string()
  .trim()
  .min(1)
  .max(255)
  // ssh would read a leading dash as an option of its own.
  .refine((host) => !host.startsWith("-"));

export interface AddingOptions {
  epoch: string;
  env: Readonly<Record<string, string | undefined>>;
  /** Aborts when the daemon stops. */
  signal: AbortSignal;
  connections(): Connection[];
  announce(message: Record<string, unknown>): void;
  add(saved: SavedComputer, secret: string): Promise<Connection>;
}

type Device = { deviceId: string; secret: string };

/** Adds computers, by pairing link or over SSH, and sets up Flecten on an SSH one again. */
export class Adding {
  readonly #hosts = new Set<string>();

  constructor(private readonly options: AddingOptions) {}

  async pair(url: string, typed: string | undefined) {
    const address = peerAddress(url);
    const code = address.code ?? typed;
    if (!code) throw refusal("bad_code", "Enter the pairing code.");
    const device = await pairAt(address.origin, code, this.#taken(), this.options.signal);
    return this.#save({ kind: "link", url: address.origin }, address.name, device);
  }

  async ssh(host: string, install: boolean) {
    const listed = this.options
      .connections()
      .some(({ saved }) => saved.route.kind === "ssh" && saved.route.host === host);
    if (listed || this.#hosts.has(host))
      throw refusal("known", "This computer is already in the list.");
    this.#hosts.add(host);
    // Ends the tunnel used for pairing; the connection opens its own.
    const pairing = new AbortController();
    try {
      const signal = this.#flow(pairing.signal);
      const ready = await this.#prepare(host, install, true, signal);
      if (!ready.code) throw refusal("ssh_start", "The computer gave no pairing code.");
      const tunnel = await openTunnel(host, ready.port, { signal, env: this.options.env });
      const { origin } = new URL(tunnel.url);
      const device = await pairAt(origin, ready.code, this.#taken(), signal).finally(() =>
        tunnel.close(),
      );
      const name = host.slice(host.lastIndexOf("@") + 1);
      return await this.#save({ kind: "ssh", host, port: ready.port }, name, device);
    } finally {
      pairing.abort();
      this.#hosts.delete(host);
    }
  }

  async update(connection: Connection) {
    const { route } = connection.saved;
    if (route.kind !== "ssh")
      throw new DaemonError(409, "command_refused", "Only an SSH computer is updated from here.");
    const ready = await this.#prepare(route.host, true, false, this.#flow());
    if (ready.port !== route.port)
      await connection.update({ route: { ...route, port: ready.port } });
    connection.retry();
  }

  #taken() {
    const others = this.options
      .connections()
      .filter((connection) => connection.status === "online")
      .map((connection) => connection.peerEpoch);
    return { own: this.options.epoch, others };
  }

  /** Signal of one attempt to reach a computer over SSH. */
  #flow(...extra: AbortSignal[]) {
    return AbortSignal.any([this.options.signal, AbortSignal.timeout(SSH_MS), ...extra]);
  }

  #prepare(host: string, install: boolean, pair: boolean, signal: AbortSignal) {
    const step = (name: ComputerStep) => this.options.announce(computersStep(host, name));
    return prepareSsh(host, { install, pair, step, signal, env: this.options.env });
  }

  /** A name the person typed for SSH stays; a link only has an address, so the computer names itself. */
  #save(route: SavedComputer["route"], name: string, { deviceId, secret }: Device) {
    const saved: SavedComputer = {
      id: `pc_${randomBytes(8).toString("hex")}`,
      name: name.slice(0, 80),
      named: route.kind === "ssh",
      route,
      deviceId,
      version: null,
      platform: null,
      lastSeenAt: null,
    };
    return this.options.add(saved, secret);
  }
}
