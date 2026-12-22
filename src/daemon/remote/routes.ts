import { execFile } from "node:child_process";
import { networkInterfaces } from "node:os";
import { setTimeout as sleep } from "node:timers/promises";
import { promisify } from "node:util";
import { z } from "zod";
import type { RemoteRoute } from "../../../shared/remote";
import { RestartPolicy } from "../restart-policy";
import { resolveCloudflared } from "./cloudflared";
import type { Storage } from "./storage";

const Status = z.object({
  BackendState: z.string(),
  Self: z.object({ DNSName: z.string() }).nullish(),
});
const Tunnel = z.object({ hostname: z.hostname() });
const run = promisify(execFile);

function tailscale(args: string[], signal: AbortSignal) {
  return run("tailscale", args, { timeout: 15000, windowsHide: true, signal });
}

function metricsPort() {
  const server = Bun.serve({ hostname: "127.0.0.1", port: 0, fetch: () => new Response(null) });
  const port = server.port;
  void server.stop(true);
  return port;
}

async function quick(port: number, signal: AbortSignal) {
  const timeout = AbortSignal.any([signal, AbortSignal.timeout(30000)]);
  while (!timeout.aborted) {
    const get = (path: string) =>
      fetch(`http://127.0.0.1:${port}/${path}`, { signal: timeout }).catch(() => null);
    // The hostname is known before the tunnel connects; /ready answers 200 once it has.
    const response = (await get("ready"))?.ok ? await get("quicktunnel") : null;
    if (response?.ok) {
      const parsed = Tunnel.safeParse(await response.json().catch(() => null));
      if (parsed.success) return parsed.data.hostname;
    }
    await sleep(500, undefined, { signal: timeout }).catch(() => undefined);
  }
}

export class Routes {
  readonly #changed: () => void;
  readonly #storage: Storage;
  readonly #restart = new RestartPolicy();
  #controller = new AbortController();
  #child: Bun.Subprocess | undefined;
  #cloudflared: string | undefined;
  #download: Promise<void> | undefined;
  #tail: RemoteRoute = { kind: "tailscale", status: "off" };
  #cloud: RemoteRoute = { kind: "cloudflare-quick", status: "off" };
  #blocked = false;

  constructor(storage: Storage, changed: () => void) {
    this.#storage = storage;
    this.#changed = changed;
  }

  list(): RemoteRoute[] {
    const { port, enabled, lan } = this.#storage.config;
    const routes: RemoteRoute[] = [];
    if (this.#blocked) routes.push({ kind: "lan", status: "error", detail: "port_in_use" });
    else if (lan) {
      for (const entries of Object.values(networkInterfaces())) {
        for (const item of entries ?? [])
          if (item.family === "IPv4" && !item.internal)
            routes.push({
              kind: "lan",
              status: enabled ? "on" : "off",
              url: `http://${item.address}:${port}`,
            });
      }
    }
    routes.push(this.#tail, this.#cloud);
    return routes;
  }

  async configure(blocked: boolean) {
    this.#blocked = blocked;
    const { enabled, port } = this.#storage.config;
    this.#configureCloud();
    this.#tail = await this.#tailscale(
      enabled && !blocked,
      `http://127.0.0.1:${port}`,
      this.#controller.signal,
    );
    this.#changed();
  }

  async #tailscale(active: boolean, url: string, signal: AbortSignal): Promise<RemoteRoute> {
    const kind = "tailscale";
    if (!Bun.which("tailscale")) return { kind, status: "unavailable", detail: "not_installed" };
    try {
      const { stdout } = await tailscale(["status", "--json"], signal);
      const status = Status.parse(JSON.parse(stdout));
      if (status.BackendState !== "Running" || !status.Self?.DNSName)
        return { kind, status: "unavailable", detail: "not_logged_in" };
      if (!active || !this.#storage.config.tailscale) return { kind, status: "off" };
      await tailscale(["serve", "--bg", "--https=8443", url], signal);
      const dns = status.Self.DNSName;
      return {
        kind,
        status: "on",
        url: `https://${dns.endsWith(".") ? dns.slice(0, -1) : dns}:8443`,
      };
    } catch {
      return { kind, status: "error", detail: "exited" };
    }
  }

  #configureCloud() {
    const { enabled, port, cloudflare } = this.#storage.config;
    const kind = cloudflare.mode === "named" ? "cloudflare-named" : "cloudflare-quick";
    if (!enabled || this.#blocked || cloudflare.mode === "off") {
      this.#cloud = { kind, status: "off" };
      return;
    }
    if (this.#child || this.#restart.pending) return;
    if (this.#cloudflared) {
      this.#startCloud(`http://127.0.0.1:${port}`, this.#cloudflared);
      return;
    }
    this.#cloud = { kind, status: "starting", detail: "downloading" };
    this.#download ??= this.#downloadCloudflared(this.#controller.signal);
    this.#changed();
  }

  async #downloadCloudflared(signal: AbortSignal) {
    const binary = await resolveCloudflared(this.#storage.profile, signal).catch(() => undefined);
    this.#download = undefined;
    const { enabled, cloudflare } = this.#storage.config;
    if (signal.aborted || !enabled || this.#blocked || cloudflare.mode === "off") return;

    const kind = cloudflare.mode === "named" ? "cloudflare-named" : "cloudflare-quick";
    if (binary === undefined) {
      this.#cloud = { kind, status: "error", detail: "download_failed" };
      this.#restart.schedule(() => this.#configureCloud());
    } else if (binary === null) {
      this.#cloud = { kind, status: "unavailable", detail: "not_installed" };
    } else {
      this.#cloudflared = binary;
      this.#configureCloud();
    }
    this.#changed();
  }

  #startCloud(url: string, binary: string) {
    const { cloudflare } = this.#storage.config;
    const token = this.#storage.secrets.cloudflareToken;
    const named = cloudflare.mode === "named";
    const kind = named ? "cloudflare-named" : "cloudflare-quick";
    if (named && (!token || !cloudflare.hostname)) {
      this.#cloud = { kind, status: "error", detail: "token_missing" };
      return;
    }
    const metrics = named ? undefined : metricsPort();
    const args = [binary, "tunnel", "--no-autoupdate"];
    if (named) args.push("run");
    else args.push("--metrics", `127.0.0.1:${metrics}`, "--url", url);
    this.#cloud = { kind, status: "starting" };
    this.#changed();
    const started = performance.now();
    const child = Bun.spawn(args, {
      stdin: "ignore",
      stdout: "ignore",
      stderr: "ignore",
      windowsHide: true,
      env: {
        ...process.env,
        TUNNEL_TOKEN: named ? token : undefined,
        BUN_FEATURE_FLAG_NO_ORPHANS: "1",
      },
    });
    this.#child = child;
    const polling = new AbortController();
    void child.exited.then((code) => {
      polling.abort();
      if (this.#child !== child) return;
      this.#child = undefined;
      // cloudflared returns cli.Exit(-1) for invalid tunnel credentials.
      const invalid =
        named && performance.now() - started < 10000 && [-1, 255, 4294967295].includes(code);
      this.#cloud = { kind, status: "error", detail: invalid ? "token_invalid" : "exited" };
      this.#changed();
      if (!named) this.#restart.schedule(() => this.#startCloud(url, binary));
    });
    const ready = (hostname: string) => {
      this.#cloud = { kind, status: "on", url: `https://${hostname}` };
      this.#restart.recovered();
      this.#changed();
    };
    if (metrics === undefined && cloudflare.hostname) ready(cloudflare.hostname);
    if (metrics !== undefined)
      void quick(metrics, AbortSignal.any([this.#controller.signal, polling.signal])).then(
        (host) => {
          if (this.#child !== child) return;
          if (host) ready(host);
          else child.kill();
        },
      );
  }

  async stop() {
    this.#controller.abort();
    this.#controller = new AbortController();
    this.#restart.cancel();
    const child = this.#child;
    this.#child = undefined;
    child?.kill("SIGKILL");
    await this.#download;
    if (this.#tail.status === "on") {
      await tailscale(["serve", "--https=8443", "off"], this.#controller.signal).catch(
        () => undefined,
      );
    }
  }
}
