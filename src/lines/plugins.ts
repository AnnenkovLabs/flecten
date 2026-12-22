import { join } from "node:path";
import { setTimeout as sleep } from "node:timers/promises";
import { z } from "zod";
import { LinesMessageOriginSchema, type LinesState } from "../../shared/lines";
import { pumpLines } from "../daemon/line-pump";
import type { ModuleManifest } from "../modules/manifest";
import { type ModulePackage, materializeModule } from "../modules/package";
import type { LinesRuntime } from "./runtime";

const In = z.discriminatedUnion("type", [
  z.object({
    type: z.literal("inbound"),
    channel: z.string(),
    text: z.string(),
    from: z.string(),
    reactTo: LinesMessageOriginSchema.shape.reactTo,
  }),
  z.object({
    type: z.literal("event"),
    event: z.string(),
    data: z.record(z.string(), z.unknown()),
  }),
]);
const Out = z.discriminatedUnion("type", [
  z.object({ type: z.literal("start"), config: z.record(z.string(), z.unknown()) }),
  z.object({
    type: z.literal("send"),
    channel: z.string(),
    text: z.string(),
    markdown: z.string(),
  }),
  z.object({
    type: z.literal("react"),
    channel: z.string(),
    reactTo: z.string(),
    emoji: z.string(),
  }),
]);
type Plugin = {
  view: LinesState["plugins"][number];
  revision: string;
  definition: NonNullable<ModuleManifest["daemon"]>;
  controller: AbortController;
  running: Promise<void>;
  write?: (input: z.infer<typeof Out>) => void;
};

export class Plugins {
  private children = new Map<string, Plugin>();
  constructor(private home: LinesRuntime) {}
  state() {
    return [...this.children.values()].map((p) => p.view);
  }
  title(key: string) {
    const [module, id] = key.split("/");
    return (
      this.children.get(module ?? "")?.definition.channels.find((c) => c.id === id)?.title ?? key
    );
  }
  send(key: string, text: string, markdown: string) {
    const [module, channel] = key.split("/");
    const plugin = this.children.get(module ?? "");
    if (channel && plugin?.view.channels.includes(channel))
      plugin.write?.({ type: "send", channel, text, markdown });
  }

  /** The service's own reaction, for a message whose plugin said it can carry one. */
  react(key: string, reactTo: string, emoji: string) {
    const [module, channel] = key.split("/");
    const plugin = this.children.get(module ?? "");
    if (channel && plugin?.view.channels.includes(channel))
      plugin.write?.({ type: "react", channel, reactTo, emoji });
  }

  async sync() {
    const { catalog } = this.home.options;
    await catalog.refresh();
    for (const [name, child] of this.children) {
      const current = catalog.modules.get(name);
      if (current?.view.enabled && child.revision === current.revision) continue;
      child.controller.abort();
      await child.running;
      this.children.delete(name);
    }
    for (const [name, module] of catalog.modules) {
      if (this.children.has(name) || !module.view.enabled || !module.view.trusted) continue;
      const { daemon } = module.manifest;
      if (!daemon) continue;
      const plugin: Plugin = {
        controller: new AbortController(),
        running: Promise.resolve(),
        revision: module.revision,
        definition: daemon,
        view: {
          module: name,
          status: "stopped",
          channels: daemon.channels.map((c) => c.id),
          events: daemon.events.map((e) => e.id),
        },
      };
      this.children.set(name, plugin);
      plugin.running = this.supervise(plugin, module);
    }
    this.home.changed();
  }

  private accept(plugin: Plugin, raw: string) {
    const msg = In.parse(JSON.parse(raw));
    const { view } = plugin;
    if (msg.type === "inbound") {
      if (!view.channels.includes(msg.channel)) return;
      const channel = view.module + "/" + msg.channel;
      const line =
        this.home.lines.find((l) => l.book.line.channels.includes(channel)) ?? this.home.first;
      this.home.background(
        line.voice.person(
          { type: "run", prompt: msg.text },
          {
            device: "plugin",
            channel,
            input: "text",
            ...(msg.reactTo ? { reactTo: msg.reactTo } : {}),
          },
        ),
      );
    } else if (view.events.includes(msg.event)) {
      const key = view.module + "/" + msg.event;
      const body = Object.entries(msg.data)
        .map(
          ([key, value]) =>
            "- " + key + ": " + (typeof value === "string" ? value : Bun.YAML.stringify(value)),
        )
        .join("\n");
      let listening = false;
      for (const line of this.home.lines)
        for (const watch of line.book.watches) {
          if ("event" in watch.when && watch.when.event === "plugin:" + key) {
            listening = true;
            if (watch.enabled) this.home.background(line.watches.start(watch, Date.now(), body));
          }
        }
      if (!listening)
        this.home.background(
          this.home.first.event({
            kind: "plugin",
            trust: "relay",
            body,
            source: key,
            dedupeKey: crypto.randomUUID(),
          }),
        );
    }
  }

  private async supervise(plugin: Plugin, module: ModulePackage) {
    const { signal } = plugin.controller;
    const delays = [1000, 2000, 4000, 8000];
    let failures = 0;
    while (!signal.aborted) {
      const snapshot = await materializeModule(this.home.options.cwd, module);
      try {
        const entry = join(snapshot.root, plugin.definition.entry);
        const child = Bun.spawn(
          [process.execPath, ...(Bun.isStandaloneExecutable ? ["--script-host"] : []), entry],
          {
            cwd: snapshot.root,
            stdin: "pipe",
            stdout: "pipe",
            stderr: "ignore",
            signal,
          },
        );
        plugin.write = (input) => {
          child.stdin.write(JSON.stringify(Out.parse(input)) + "\n");
          void child.stdin.flush();
        };
        plugin.write({ type: "start", config: {} });
        plugin.view.status = "running";
        this.home.changed();
        try {
          await pumpLines(
            child.stdout,
            4 * 1024 * 1024,
            (raw) => this.accept(plugin, raw),
            () => child.kill(),
          );
        } finally {
          child.kill();
          await child.exited;
        }
      } catch {
        plugin.view.status = "failed";
      } finally {
        delete plugin.write;
        await snapshot.close();
      }
      plugin.view.status = signal.aborted ? "stopped" : "failed";
      this.home.changed();
      if (!signal.aborted)
        await sleep(delays[failures++] ?? 30000, undefined, { signal }).catch(() => undefined);
    }
  }
  async stop() {
    for (const plugin of this.children.values()) plugin.controller.abort();
    await Promise.all([...this.children.values()].map((p) => p.running));
  }
}
