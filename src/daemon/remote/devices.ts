import { createHash, randomBytes, randomInt, timingSafeEqual } from "node:crypto";
import {
  REMOTE_COOKIE,
  REMOTE_DEVICE_IDLE_MS,
  REMOTE_PAIRING_TTL_MS,
  type RemoteDevice,
  type RemotePairing,
  type RemotePushSubscription,
  type RemoteRoute,
} from "../../../shared/remote";
import { registerRedactionSecret } from "../../util/redact";
import { DaemonError } from "../problem";
import type { Device, Storage } from "./storage";

const alphabet = "23456789ABCDEFGHJKLMNPQRSTUVWXYZ";

function digest(secret: string) {
  return createHash("sha256").update(secret).digest();
}

export function cookie(value: string, secure: boolean) {
  return `${REMOTE_COOKIE}=${value}; HttpOnly; SameSite=Strict; Path=/; Max-Age=${value ? 2592000 : 0}${secure ? "; Secure" : ""}`;
}

export interface Connection {
  activity?(): void;
  visible: boolean;
  close(): void;
  detach(): void;
}

export class Devices {
  readonly #codes = new Map<string, { expires: number; forget(): void }>();
  readonly #failures = new Map<string, { times: number[]; until: number }>();
  readonly #streams = new Map<string, Set<Connection>>();
  readonly #issued = new Map<string, number>();
  readonly #written = new Map<string, number>();
  readonly #storage: Storage;
  readonly #changed: () => void;

  constructor(storage: Storage, changed: () => void) {
    this.#storage = storage;
    this.#changed = changed;
  }

  describe(
    { id, label, createdAt, lastSeenAt, push, kind, layout }: Device,
    current?: string,
  ): RemoteDevice {
    return {
      id,
      label,
      createdAt,
      lastSeenAt,
      push: !!push,
      kind: kind ?? layout ?? "phone",
      online: this.#streams.has(id),
      ...(current === id ? { current: true } : {}),
    };
  }

  list(current?: string) {
    return this.#storage.devices.map((device) => this.describe(device, current));
  }

  #remove(code: string) {
    this.#codes.get(code)?.forget();
    this.#codes.delete(code);
  }

  pairing(routes: RemoteRoute[]): RemotePairing {
    if (!this.#storage.config.enabled)
      throw new DaemonError(409, "remote_disabled", "remote control is disabled");
    const code = Array.from({ length: 12 }, () => alphabet[randomInt(alphabet.length)]).join("");
    const expires = Date.now() + REMOTE_PAIRING_TTL_MS;
    for (const old of this.#codes.keys()) if (this.#codes.size >= 5) this.#remove(old);
    this.#codes.set(code, { expires, forget: registerRedactionSecret(code) });
    return {
      code,
      expiresAt: new Date(expires).toISOString(),
      links: routes.flatMap((route) =>
        route.status === "on" && route.url
          ? [{ route: route.kind, url: `${route.url}/pair#code=${code}` }]
          : [],
      ),
    };
  }

  async pair(
    peer: string,
    input: string,
    label = "Phone",
    layout: "phone" | "browser" = "phone",
    kind?: "computer",
  ) {
    const code = input.replaceAll(" ", "").replaceAll("-", "").toUpperCase();
    const now = Date.now();
    const failures = this.#failures.get(peer) ?? { times: [], until: 0 };
    const blocked = () => new DaemonError(429, "pair_rate_limited", "too many failed attempts");
    if (failures.until > now) throw blocked();
    const live = this.#codes.get(code);
    if (!live || live.expires <= now) {
      failures.times = failures.times.filter((time) => now - time < 60000);
      failures.times.push(now);
      this.#failures.set(peer, failures);
      if (failures.times.length > 10) {
        failures.until = now + 60000;
        throw blocked();
      }
      throw new DaemonError(401, "invalid_pairing", "invalid or expired pairing code");
    }
    this.#remove(code);
    const id = `dev_${randomBytes(8).toString("hex")}`;
    const secret = randomBytes(32).toString("base64url");
    this.#storage.protect(secret);
    const createdAt = new Date(now).toISOString();
    const device = {
      id,
      label,
      createdAt,
      lastSeenAt: createdAt,
      layout,
      ...(kind ? { kind } : {}),
      secretHash: digest(secret).toString("hex"),
    };
    this.#storage.devices.push(device);
    this.#written.set(id, now);
    await this.#storage.saveDevices();
    this.#changed();
    return { device: this.describe(device, id), value: `${id}.${secret}` };
  }

  async authenticate(request: Request, secure: boolean) {
    const value =
      request.headers
        .get("cookie")
        ?.split(";")
        .map((part) => part.trim())
        .find((part) => part.startsWith(`${REMOTE_COOKIE}=`))
        ?.slice(REMOTE_COOKIE.length + 1) ?? "";
    const dot = value.indexOf(".");
    const id = value.slice(0, dot);
    const secret = value.slice(dot + 1);
    const device = this.#storage.devices.find((item) => item.id === id);
    const now = Date.now();
    if (
      !device ||
      now - Date.parse(device.lastSeenAt) > REMOTE_DEVICE_IDLE_MS ||
      !timingSafeEqual(digest(secret), Buffer.from(device.secretHash, "hex"))
    ) {
      throw new DaemonError(401, "unauthenticated", "a valid device cookie is required");
    }
    this.#storage.protect(secret);
    const written = this.#written.get(id) ?? Date.parse(device.lastSeenAt);
    device.lastSeenAt = new Date(now).toISOString();
    this.#written.set(id, written);
    if (now - written >= 60000) {
      this.#written.set(id, now);
      await this.#storage.saveDevices();
      this.#changed();
    }
    const renew = now - (this.#issued.get(id) ?? Date.parse(device.createdAt)) > 86400000;
    if (renew) this.#issued.set(id, now);
    return { device, renew: renew ? cookie(value, secure) : undefined };
  }

  async push(device: Device, subscription?: RemotePushSubscription) {
    this.#storage.protect(subscription?.endpoint, subscription?.keys.auth);
    device.push = subscription;
    await this.#storage.saveDevices();
    this.#changed();
  }

  connect(id: string, close: () => void): Connection {
    const streams = this.#streams.get(id) ?? new Set<Connection>();
    const stream = {
      visible: false,
      close,
      detach: () => {
        if (!streams.delete(stream) || streams.size) return;
        this.#streams.delete(id);
        this.#changed();
      },
    };
    streams.add(stream);
    this.#streams.set(id, streams);
    if (streams.size === 1) this.#changed();
    return stream;
  }

  visible(id: string) {
    return [...(this.#streams.get(id) ?? [])].some((stream) => stream.visible);
  }

  #disconnect(id: string) {
    for (const stream of this.#streams.get(id) ?? []) {
      stream.close();
      stream.detach();
    }
  }

  async revoke(id: string) {
    this.#storage.devices = this.#storage.devices.filter((device) => device.id !== id);
    this.#disconnect(id);
    this.#issued.delete(id);
    this.#written.delete(id);
    await this.#storage.saveDevices();
    this.#changed();
  }

  close() {
    for (const code of this.#codes.keys()) this.#remove(code);
    for (const id of this.#streams.keys()) this.#disconnect(id);
  }
}
