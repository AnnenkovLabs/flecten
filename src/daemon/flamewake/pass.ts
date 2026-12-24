import type { FSWatcher } from "node:fs";
import { basename, dirname } from "node:path";
import { z } from "zod";
import type { FlamewakeDaemonAsk, FlamewakeTell } from "../../../shared/flamewake";
import { LinesStateSchema } from "../../../shared/lines";
import { readProjectIndex } from "../../../shared/project-index.cjs";
import { isObject } from "../../util/json";
import { watchPath } from "../../util/watch-path";
import type { LinesObserver } from "../lines";
import type { Workspace } from "../workspace";
import type { WorkspaceRegistry } from "../workspaces";

const Reply = z.object({ ok: z.boolean() });
const Result = z.object({ stopReason: z.string(), summary: z.string() });

interface Run {
  workspace: Workspace;
  release(): void;
  requests: Set<string>;
  message: string;
  worker: boolean;
  pending: string[] | undefined;
  from: string;
}

export class Pass {
  private started = false;
  private watcher: FSWatcher | undefined;
  private projects = new Map<string, string>();
  private names = new Map<string, string>();
  private runs = new Map<string, Run>();
  private last = "";

  constructor(
    private profile: string,
    private registry: WorkspaceRegistry,
    private lines: LinesObserver,
    private send: (ask: FlamewakeDaemonAsk) => void,
  ) {}

  start() {
    this.started = true;
    this.watcher = watchPath(this.profile, {}, (name) => {
      if (name === "projects.json") this.readProjects();
    });
    this.lines.onHome = () => this.home();
    this.home();
  }

  stop() {
    this.started = false;
    this.watcher?.close();
    this.lines.onHome = undefined;
    this.last = "";
  }

  private readProjects() {
    const saved = readProjectIndex(this.profile).projects.filter((p) => !p.location);
    this.projects.clear();
    for (const { name, path } of saved) {
      const duplicate =
        this.names.has(name) || saved.some((p) => p.path !== path && p.name === name);
      this.projects.set(duplicate ? `${name} (${basename(dirname(path))})` : name, path);
    }
    this.publish();
  }

  private publish() {
    const lines = [...this.names.keys()];
    const projects = [...this.projects.keys()];
    const next = JSON.stringify({ lines, projects });
    if (this.last === next) return;
    this.last = next;
    this.send({ type: "flecten", lines, projects });
  }

  private home() {
    const home = this.lines.home;
    this.names.clear();
    this.readProjects();
    if (!home) return;
    void home
      .request({ type: "lines.state" }, 20_000)
      .then((line) => {
        if (this.started && this.lines.home === home) this.updateLines(JSON.parse(line));
      })
      .catch(() => undefined);
  }

  private updateLines(raw: unknown) {
    const state = LinesStateSchema.safeParse(raw);
    if (!state.success) return;
    this.names = new Map(state.data.lines.map(({ line }) => [line.name, line.id]));
    this.readProjects();
  }

  async accept({ id, to, text }: Extract<FlamewakeTell, { type: "pass" }>) {
    const reply = (ok: boolean, text = "") => this.send({ type: "passed", id, ok, text });
    const lineId = this.names.get(to);
    if (lineId) {
      const home = this.lines.home;
      if (!home || home.info().state === "stopped") return reply(false, "Lines is offline.");
      const command = {
        type: "lines.send",
        lineId,
        text,
        context: [],
        origin: { device: "desktop", input: "voice" },
      };
      try {
        const result = Reply.parse(JSON.parse(await home.request(command, 20_000)));
        if (result.ok) return reply(true);
      } catch {
        return reply(false, "Lines is offline.");
      }
      return reply(false, "The line could not take this message.");
    }
    const cwd = this.projects.get(to);
    if (!cwd) return reply(false, "No line or project has that name.");
    const sessionId = "s_" + crypto.randomUUID();
    try {
      const workspace = this.registry.open({ cwd });
      const run: Run = {
        from: to,
        workspace,
        release: workspace.retainTask(),
        requests: new Set(),
        message: "",
        worker: false,
        pending: [],
      };
      this.runs.set(sessionId, run);
      const command = { type: "run", sessionId, prompt: text };
      const result = Reply.parse(JSON.parse(await workspace.request(command, 20_000)));
      if (!result.ok) {
        this.release(sessionId);
        return reply(false, "The project could not start the task.");
      }
      reply(true);
      for (const text of run.pending ?? []) this.send({ type: "told", from: to, text });
      run.pending = undefined;
    } catch {
      this.release(sessionId);
      reply(false, "The project could not start the task.");
    }
  }

  private release(id: string) {
    this.runs.get(id)?.release();
    this.runs.delete(id);
  }

  observe(workspace: Workspace, raw: Record<string, unknown>) {
    if (this.started && workspace === this.lines.home && raw.type === "lines.changed")
      return this.updateLines(raw.state);
    if (raw.type === "runtime.exhausted") {
      for (const [id, run] of this.runs) {
        if (run.workspace !== workspace) continue;
        this.send({ type: "told", from: run.from, text: "The project stopped working." });
        this.release(id);
      }
    }
    const id = raw.sessionId;
    if (typeof id !== "string") return;
    const run = this.runs.get(id);
    if (!run || run.workspace !== workspace) return;
    const tell = (text: string) => {
      if (run.pending) run.pending.push(text);
      else this.send({ type: "told", from: run.from, text });
    };
    const worker = raw.type === "worker.event";
    let event = worker && isObject(raw.event) ? raw.event : raw;
    if (worker && event.type === "session.started") run.worker = true;
    if (worker && event.type === "session.finished") run.worker = false;
    if (event.type === "subagent.event" && isObject(event.event)) event = event.event;
    if (event.type === "approval.requested" || event.type === "question.requested") {
      const request = event.approval ?? event.question;
      if (isObject(request) && typeof request.id === "string" && !run.requests.has(request.id)) {
        run.requests.add(request.id);
        tell("It waits for the user's answer in Flecten.");
      }
    }
    if (raw.type === "message.finished" && !raw.private && typeof raw.text === "string")
      run.message = raw.text.slice(0, 1500);
    if (raw.type === "error" && raw.code === "run_failed") {
      tell(String(raw.message));
      this.release(id);
    }
    if (raw.type === "session.finished" && !run.worker) {
      const result = Result.safeParse(raw.result);
      if (!result.success) return;
      const { stopReason, summary } = result.data;
      const success = stopReason === "done" || stopReason === "end";
      tell(((success && run.message) || summary || stopReason).slice(0, 1500));
      this.release(id);
    }
  }
}
