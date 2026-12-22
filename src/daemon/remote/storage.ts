import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { z } from "zod";
import {
  REMOTE_DEFAULT_PORT,
  RemoteDeviceSchema,
  RemotePushSubscriptionSchema,
  type RemoteSettingsPatch,
  RemoteSettingsPatchSchema,
  RemoteStateSchema,
} from "../../../shared/remote";
import { atomicWrite } from "../../util/atomic";
import { Mutex } from "../../util/mutex";
import { registerRedactionSecret } from "../../util/redact";
import { generateVapid } from "./web-push";

const settings = RemoteSettingsPatchSchema.shape;
const Config = z.strictObject({
  enabled: settings.enabled.default(false),
  port: RemoteStateSchema.shape.port.default(REMOTE_DEFAULT_PORT),
  lan: settings.lan.default(false),
  keepAwake: settings.keepAwake.default(true),
  background: settings.background.default(false),
  tailscale: settings.tailscale.default(false),
  cloudflare: settings.cloudflare.unwrap().omit({ token: true }).default({ mode: "off" }),
});
export type Config = z.infer<typeof Config>;
const Secrets = z.object({
  vapid: z.object({ publicKey: z.string(), privateKey: z.string() }).optional(),
  cloudflareToken: z.string().optional(),
});
const Device = RemoteDeviceSchema.pick({ id: true, label: true }).extend({
  createdAt: z.iso.datetime(),
  lastSeenAt: z.iso.datetime(),
  layout: z.enum(["phone", "browser"]).optional(),
  /** A computer linked to this server; `shared` is what it last offered. */
  kind: z.literal("computer").optional(),
  shared: z.array(z.object({ path: z.string(), name: z.string() })).optional(),
  secretHash: z.hex().length(64),
  push: RemotePushSubscriptionSchema.optional(),
});
export type Device = z.infer<typeof Device>;

export class Storage {
  config: Config;
  secrets: z.infer<typeof Secrets>;
  devices: Device[];
  readonly #dir: string;
  readonly #writes = new Mutex();
  readonly #secrets = new Map<string, () => void>();

  constructor(readonly profile: string) {
    this.#dir = join(profile, "remote");
    const load = (name: string, fallback: unknown): unknown => {
      const path = join(this.#dir, name);
      return existsSync(path) ? JSON.parse(readFileSync(path, "utf8")) : fallback;
    };
    this.config = Config.parse(load("config.json", { cloudflare: { mode: "quick" } }));
    this.secrets = Secrets.parse(load("secrets.json", {}));
    this.devices = Device.array().parse(load("devices.json", []));
    this.protect(this.secrets.vapid?.privateKey, this.secrets.cloudflareToken);
    for (const device of this.devices) this.protect(device.push?.endpoint, device.push?.keys.auth);
  }

  protect(...values: (string | undefined)[]) {
    for (const value of values)
      if (value && !this.#secrets.has(value))
        this.#secrets.set(value, registerRedactionSecret(value));
  }

  async close() {
    await this.#writes.run(async () => {
      for (const forget of this.#secrets.values()) forget();
    });
  }

  async change(patch: RemoteSettingsPatch) {
    const config = Config.parse({ ...this.config, ...patch });
    const token = patch.cloudflare?.token;
    if (token || (config.enabled && !this.secrets.vapid)) {
      if (token) this.secrets.cloudflareToken = token;
      if (config.enabled) this.secrets.vapid ??= generateVapid();
      this.protect(token, this.secrets.vapid?.privateKey);
      await this.#save("secrets.json", this.secrets);
    }
    await this.#save("config.json", config);
    this.config = config;
  }

  saveDevices() {
    return this.#save("devices.json", this.devices);
  }

  #save(name: string, value: unknown) {
    return this.#writes.run(() =>
      atomicWrite(join(this.#dir, name), `${JSON.stringify(value)}\n`, 0o600),
    );
  }
}
