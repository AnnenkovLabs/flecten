import { existsSync } from "node:fs";
import { mkdir } from "node:fs/promises";
import { dirname, join } from "node:path";
import { setTimeout as sleep } from "node:timers/promises";
import { z } from "zod";
import {
  type FlamewakeAsk,
  FlamewakeAskSchema,
  type FlamewakeDaemonAsk,
  type FlamewakeStatus,
  FlamewakeTellSchema,
} from "../../../shared/flamewake";
import { loadSecrets, saveSecrets } from "../../config/secrets";
import { atomicWrite } from "../../util/atomic";
import { settleChildPipe } from "../../util/child-pipe";
import { Mutex } from "../../util/mutex";
import { redact, registerRedactionSecret } from "../../util/redact";
import type { WireCommand } from "../command-check";
import type { DaemonOptions } from "../daemon";
import { pumpLines } from "../line-pump";
import type { LinesObserver } from "../lines";
import { DaemonError } from "../problem";
import { RestartPolicy } from "../restart-policy";
import { MAX_RUNTIME_LINE_CHARS } from "../runtime-process";
import { failedResponse, flamewakeChanged, flamewakeTell } from "../wire";
import type { WorkspaceSink } from "../workspace";
import type { WorkspaceRegistry } from "../workspaces";
import { History } from "./history";
import { Models } from "./models";
import { Pass } from "./pass";
import { DesktopTasks } from "./tasks";

const KEY = "FIREWORKS_API_KEY";
const Settings = z.object({ enabled: z.boolean() });
const stopped = "Flamewake stopped working.";

function binary(options: DaemonOptions) {
  if (options.server) return;
  const name = process.platform === "win32" ? "flecten-flamewake.exe" : "flecten-flamewake";
  const override = (options.env ?? process.env).FLECTEN_FLAMEWAKE;
  const paths = override ? [override] : [join(dirname(process.execPath), name)];
  if (!override && !Bun.isStandaloneExecutable)
    paths.push(join(import.meta.dir, "../../../dist", name));
  return paths.find((path) => existsSync(path));
}

export class Flamewake {
  readonly tasks: DesktopTasks;
  status: FlamewakeStatus;
  history = new History();
  readonly pass: Pass;
  private readonly models: Models;
  private readonly path;
  private readonly settings;
  private readonly homes = new Set<WorkspaceSink>();
  private readonly secrets = new Map<string, () => void>();
  private readonly changes = new Mutex();
  private child: Bun.Subprocess<"pipe", "pipe", "pipe"> | undefined;
  private finished: Promise<void> | undefined;
  private restarts: RestartPolicy;
  private needs = "";
  private enabled = false;

  constructor(
    private profile: string,
    private options: DaemonOptions,
    private registry: WorkspaceRegistry,
    lines: LinesObserver,
  ) {
    this.path = binary(options);
    this.settings = join(profile, "flamewake.json");
    this.status = { status: this.path ? "off" : "missing", error: null };
    this.tasks = new DesktopTasks(lines);
    this.pass = new Pass(profile, registry, lines, (ask) => {
      if (this.child && this.enabled) this.send(ask);
    });
    this.models = new Models(profile, options.env ?? process.env, (ask) => {
      if (this.child && this.enabled) this.send(ask);
    });
    this.restarts = new RestartPolicy(options.restartDelaysMs);
  }

  async start() {
    if (!this.path || !existsSync(this.settings)) return;
    // A damaged file must not keep the whole daemon from starting.
    const saved = Settings.safeParse(
      await Bun.file(this.settings)
        .json()
        .catch(() => undefined),
    );
    if (!saved.success) this.options.log?.("[flamewake] flamewake.json is damaged; it stays off.");
    if (saved.data?.enabled) await this.changes.run(() => this.enable(true));
  }

  stop() {
    return this.changes.run(async () => {
      await this.enable(false);
      for (const forget of this.secrets.values()) forget();
      this.secrets.clear();
    });
  }

  command(command: WireCommand, requestId: string, stream?: WorkspaceSink) {
    if (!["flamewake.state", "flamewake.enable", "flamewake.ask"].includes(command.type)) return;
    const reply = { type: "response", ok: true, requestId };
    return this.changes
      .run(async () => {
        if (command.type === "flamewake.enable" && this.path) {
          if (typeof command.on !== "boolean")
            return failedResponse(requestId, "Choose on or off.");
          await atomicWrite(this.settings, JSON.stringify({ enabled: command.on }) + "\n", 0o600);
          await this.enable(command.on);
        }
        if (command.type === "flamewake.ask") {
          const parsed = FlamewakeAskSchema.safeParse(command.ask);
          if (!parsed.success || parsed.data.type === "ready")
            return failedResponse(requestId, "Invalid Flamewake request.");
          const ask = parsed.data;
          if (ask.type === "home") {
            if (stream?.local) this.home(stream, ask.on);
            return reply;
          }
          if (!this.child) return failedResponse(requestId, "Flamewake is not running.");
          if (ask.type === "set" && ask.name === "key") {
            if (typeof ask.value !== "string") return failedResponse(requestId, "Enter a key.");
            this.register(ask.value);
            if (ask.value) await saveSecrets(this.profile, { [KEY]: ask.value });
            else await saveSecrets(this.profile, {}, { deletes: [KEY] });
          }
          if (ask.type === "clear") this.history.talk.length = 0;
          this.send(ask);
          return reply;
        }
        const history = this.path
          ? [await this.models.list(), ...this.history.list()]
          : this.history.list();
        return { ...reply, ...this.status, history };
      })
      .catch(() => failedResponse(requestId, "Flamewake could not complete the request."));
  }

  private register(key: string) {
    if (key && !this.secrets.has(key)) this.secrets.set(key, registerRedactionSecret(key));
  }

  private mask(text: string) {
    for (const key of this.secrets.keys()) text = text.replaceAll(key, "[redacted]");
    return text;
  }

  private home(stream: WorkspaceSink, on: boolean) {
    const before = this.homes.size > 0;
    if (on) {
      this.homes.add(stream);
      stream.onDetach = () => this.home(stream, false);
    } else this.homes.delete(stream);
    if (this.child && before !== this.homes.size > 0) this.send({ type: "home", on });
  }

  private change(status: FlamewakeStatus["status"], error: string | null = null) {
    if (this.status.status === status && this.status.error === error) return;
    this.status = { status, error };
    this.registry.announce(flamewakeChanged(this.status));
  }

  private async enable(on: boolean) {
    if (!this.path) return;
    if (on) {
      if (this.enabled && this.status.status !== "failed") return;
      this.enabled = true;
      this.restarts = new RestartPolicy(this.options.restartDelaysMs);
      return this.spawn();
    }
    this.enabled = false;
    this.change("off");
    this.restarts.cancel();
    const child = this.child;
    if (child) {
      this.send({ type: "quit" });
      const timer = setTimeout(() => child.kill("SIGKILL"), 5000);
      try {
        await this.finished;
      } finally {
        clearTimeout(timer);
      }
    }
    this.history = new History();
  }

  send(ask: FlamewakeAsk | FlamewakeDaemonAsk) {
    const child = this.child;
    if (!child) throw new DaemonError(409, "command_refused", "Flamewake is not running.");
    settleChildPipe(() => child.stdin.write(JSON.stringify(ask) + "\n"));
    settleChildPipe(() => child.stdin.flush());
  }

  private async spawn() {
    if (!this.path || !this.enabled) return;
    this.change("starting");
    this.history = new History();
    this.needs = "";
    const memory = join(this.profile, "atlas", "flamewake");
    const env = this.options.env ?? process.env;
    try {
      await mkdir(memory, { recursive: true, mode: 0o700 });
      const key = (await loadSecrets(this.profile, [KEY]))[KEY] || env[KEY];
      if (key) this.register(key);
      this.child = Bun.spawn([this.path], {
        env: { ...env, ...(key ? { [KEY]: key } : {}), FLAMEWAKE_MEMORY: memory },
        stdin: "pipe",
        stdout: "pipe",
        stderr: "pipe",
        windowsHide: true,
      });
    } catch {
      this.exited(null);
      return;
    }
    const child = this.child;
    const invalid = () => this.options.log?.("[flamewake] Invalid engine output.");
    const drained = Promise.allSettled([
      pumpLines(child.stdout, MAX_RUNTIME_LINE_CHARS, (line) => this.receive(line), invalid),
      pumpLines(
        child.stderr,
        MAX_RUNTIME_LINE_CHARS,
        (line) => this.options.log?.("[flamewake] " + redact(this.mask(line))),
        invalid,
      ),
    ]);
    this.finished = child.exited.then(async () => {
      await Promise.race([drained, sleep(2000)]);
      this.exited(child.exitCode);
    });
    this.send({ type: "ready" });
    this.pass.start();
    if (this.homes.size) this.send({ type: "home", on: true });
  }

  private exited(code: number | null) {
    this.child = undefined;
    this.models.stop();
    this.pass.stop();
    this.tasks.failAll();
    if (!this.enabled) return;
    if (code === 3 || !this.restarts.schedule(() => void this.changes.run(() => this.spawn()))) {
      this.change("failed", this.needs || stopped);
    } else {
      this.history = new History();
      this.change("starting");
    }
  }

  private receive(line: string) {
    let raw: unknown;
    try {
      raw = JSON.parse(line, (_, value) => (typeof value === "string" ? this.mask(value) : value));
    } catch {
      raw = undefined;
    }
    const parsed = FlamewakeTellSchema.safeParse(raw);
    if (!parsed.success) {
      this.options.log?.("[flamewake] Invalid engine output.");
      return;
    }
    const tell = parsed.data;
    if (tell.type === "finished") return this.tasks.finish(tell.task, tell.ok, tell.text);
    if (!this.enabled) return;
    if (tell.type === "think") return this.models.think(tell);
    if (tell.type === "unthink") return this.models.unthink(tell.id);
    if (tell.type === "models") return;
    if (tell.type === "pass") {
      void this.pass.accept(tell);
      return;
    }
    if (tell.type === "hello") {
      this.restarts.recovered();
      this.change("on");
    }
    if (tell.type === "state" && tell.state === "needs") this.needs = tell.text;
    this.history.remember(tell);
    const event = flamewakeTell(tell);
    if (tell.type === "level" || tell.type === "heard" || tell.type === "fuse")
      this.registry.live(event, tell.type === "level");
    else this.registry.announce(event);
  }
}
