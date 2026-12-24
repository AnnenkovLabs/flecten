import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { z } from "zod";
import { isHuman } from "../../shared/actor";
import {
  LINES_HOME_DIR,
  LinesMessageOriginSchema,
  LinesSettingsSchema,
  LinesStateSchema,
  type LinesTask,
} from "../../shared/lines";
import { PendingQuestionSchema } from "../../shared/question";
import { CONFIG_FILE } from "../config/load";
import { minute } from "../lines/files";
import { Approval } from "../lines/inbox";
import { canonicalPath } from "../util/canonical-path";
import { isObject } from "../util/json";
import type { Workspace } from "./workspace";

/** What the observer needs of a folder: a real workspace, or a project of a linked computer. */
export type ObservedWorkspace = Pick<Workspace, "id" | "cwd" | "retainTask">;

export function linesHome(profile: string, config = join(profile, CONFIG_FILE)) {
  const settings = existsSync(config)
    ? z
        .object({ lines: LinesSettingsSchema.optional() })
        .parse(JSON.parse(readFileSync(config, "utf8"))).lines
    : undefined;
  return settings?.enabled === false ? undefined : canonicalPath(join(profile, LINES_HOME_DIR));
}

const alerts = z.array(
  z.object({
    kind: z.string(),
    incidentId: z.string(),
    cause: z.string().optional(),
    until: z.number().optional(),
  }),
);
const Origin = LinesMessageOriginSchema.or(z.literal("lines")).optional();
const Result = z.object({ stopReason: z.string(), summary: z.string() });

class Observed {
  last = Date.now();
  running = false;
  worker = false;
  task = false;
  pending = new Set<string>();
  reported = new Map<string, number>();
  watchdog = new Map<string, { since: number; detail: string }>();
  paths = new Set<string>();
  /** Plain sentences on the running commands, by call id. */
  explained = new Map<string, string>();
  output = "";
  final = "";
  release: (() => void) | undefined;
}

export class LinesObserver {
  home: Workspace | undefined;
  onHome: (() => void) | undefined;
  /** Where events go when the Lines home is not here: the person's computer reports only activity. */
  sink: ((event: Record<string, unknown>) => void) | undefined;
  readonly listeners = new Set<(state: Record<string, unknown>) => void>();
  private seen = new Map<ObservedWorkspace, Map<string, Observed>>();
  private timer: ReturnType<typeof setInterval> | undefined;
  private owners = new Set<string>();

  /** Opens the Lines home on the first Lines command of a profile that has none yet. */
  wake?: () => Promise<Workspace | undefined>;

  start(home: Workspace) {
    this.home = home;
    this.onHome?.();
    this.timer = setInterval(() => this.check(), 10000);
    this.timer.unref();
  }
  stop() {
    clearInterval(this.timer);
    this.home = undefined;
    this.onHome?.();
  }
  send(event: Record<string, unknown>) {
    if (this.sink) this.sink(event);
    else this.home?.command({ type: "lines.event", ...event }, "daemon");
  }

  private incident(
    workspace: ObservedWorkspace,
    id: string,
    session: Observed,
    kind: string,
    detail: string,
  ) {
    const now = Date.now();
    if (now - (session.reported.get(kind) ?? 0) < 10 * minute) return;
    session.reported.set(kind, now);
    this.send({
      kind: "incident",
      project: workspace.cwd,
      sessionId: id,
      source: workspace.cwd,
      trust: "relay",
      dedupeKey: [workspace.id, id, kind, now].join("/"),
      body: [
        kind,
        detail,
        session.output.split("\n").slice(-15).join("\n"),
        "Changed files: " + session.paths.size,
      ]
        .filter(Boolean)
        .join("\n"),
    });
  }

  private check() {
    const now = Date.now();
    for (const [workspace, sessions] of this.seen)
      for (const [id, session] of sessions) {
        if (!(session.running || session.worker) || session.pending.size) continue;
        if (now - session.last >= 10 * minute)
          this.incident(workspace, id, session, "silent session", "No activity for ten minutes.");
        for (const alert of session.watchdog.values())
          if (now - alert.since >= 90000)
            this.incident(workspace, id, session, "watchdog", alert.detail);
      }
  }

  observe(workspace: ObservedWorkspace, raw: Record<string, unknown>) {
    if (!this.home) return;
    if (workspace === this.home) {
      if (raw.type === "lines.changed") {
        const state = LinesStateSchema.parse(raw.state);
        for (const notify of this.listeners) notify(raw);
        this.owners = new Set(
          state.lines.flatMap((line) =>
            line.tasks.map((task) => task.project + "/" + task.sessionId),
          ),
        );
      }
      return;
    }
    const sessions = this.seen.get(workspace) ?? new Map<string, Observed>();
    this.seen.set(workspace, sessions);
    const id = raw.type === "runtime.exhausted" ? "workspace" : raw.sessionId;
    if (typeof id !== "string") return;
    const session = sessions.get(id) ?? new Observed();
    sessions.set(id, session);
    session.last = Date.now();
    const worker = raw.type === "worker.event";
    let event = worker && isObject(raw.event) ? raw.event : raw;
    const child = event.type === "subagent.event";
    if (child && isObject(event.event)) event = event.event;
    const task = (
      state: LinesTask["state"] | undefined,
      body: string,
      key: string,
      fields: object = {},
    ) => {
      if (!session.task && !this.owners.has(workspace.cwd + "/" + id)) return;
      this.send({
        kind: "task",
        ...fields,
        project: workspace.cwd,
        sessionId: id,
        state,
        body,
        source: workspace.cwd,
        trust: "relay",
        reason: state,
        dedupeKey: workspace.id + "/" + id + "/" + state + "/" + key,
      });
    };
    const finish = (state: LinesTask["state"], body: string) => {
      session.running = false;
      session.worker = false;
      session.release?.();
      session.release = undefined;
      task(state, body, String(raw.timestamp ?? Date.now()));
    };
    switch (event.type) {
      case "run":
        session.task = true;
        session.release ??= workspace.retainTask();
        break;
      case "runtime.exhausted":
        this.incident(workspace, id, session, "runtime stopped", "Restart attempts exhausted.");
        for (const [key, active] of sessions)
          if (key !== id) {
            active.release?.();
            sessions.delete(key);
          }
        break;
      case "session.state": {
        if (isObject(event.state) && typeof event.state.running === "boolean" && !child) {
          if (worker) session.worker = event.state.running;
          else session.running = event.state.running;
        }
        if (event.watchdog) {
          const current = alerts.parse(event.watchdog);
          for (const key of session.watchdog.keys())
            if (!current.some((a) => a.incidentId === key)) session.watchdog.delete(key);
          for (const alert of current)
            if (!session.watchdog.has(alert.incidentId))
              session.watchdog.set(alert.incidentId, {
                since: Date.now(),
                detail: [alert.kind, alert.cause, alert.until].filter(Boolean).join(" "),
              });
        }
        break;
      }
      case "session.started":
      case "steer.applied": {
        if (child) break;
        if (worker) {
          session.worker = true;
          break;
        }
        const origin = Origin.parse(event.origin);
        if (origin === "lines") session.task = true;
        else if (!event.internal && !event.resumed && !event.continuation && isHuman(event.actor))
          this.send({ kind: "activity", device: origin?.device ?? "desktop", written: true });
        session.running = true;
        session.final = "";
        break;
      }
      case "approval.requested": {
        const a = Approval.parse(event.approval);
        const explanation = a.callId && session.explained.get(a.callId);
        if (explanation) a.explanation = explanation;
        session.pending.add(a.id);
        task(
          "waiting_approval",
          a.tool + " " + a.target + " " + a.reason.slice(0, 400) + " (" + a.id + ")",
          a.id,
          { pending: { approval: a } },
        );
        break;
      }
      case "tool.explained": {
        const { callId, explanation: text } = event;
        if (typeof callId !== "string" || typeof text !== "string") break;
        session.explained.set(callId, text);
        if (session.pending.size) task(undefined, "", callId, { explained: { callId, text } });
        break;
      }
      case "question.requested": {
        const q = PendingQuestionSchema.parse(event.question);
        session.pending.add(q.id);
        task(
          "waiting_answer",
          q.questions
            .map(
              (i) =>
                i.question + " " + i.options.map((o) => o.label).join(", ") + " (" + q.id + ")",
            )
            .join("\n"),
          q.id,
          { pending: { question: q } },
        );
        break;
      }
      case "approval.resolved":
      case "question.resolved": {
        const key = String(isObject(event.resolution) ? event.resolution.id : event.id);
        session.pending.delete(key);
        task(session.pending.size ? undefined : "running", "", key, { resolved: key });
        break;
      }
      case "task.progress":
        // GitHub threads show the progress of the tasks a line delegated for them.
        if (!child && (session.task || this.owners.has(workspace.cwd + "/" + id)))
          this.send({
            kind: "task.progress",
            project: workspace.cwd,
            sessionId: id,
            progress: event.progress,
          });
        break;
      case "tool.output":
        if (typeof event.text === "string")
          session.output = (session.output + event.text).split("\n").slice(-15).join("\n");
        break;
      case "tool.finished": {
        if (!isObject(event.call) || !isObject(event.result)) break;
        const { name } = event.call;
        if (typeof event.call.id === "string") session.explained.delete(event.call.id);
        const { data, output } = event.result;
        if ((name === "bash" || name === "terminal") && typeof output === "string")
          session.output = output.split("\n").slice(-15).join("\n");
        if (event.result.ok && isObject(data)) {
          if (
            (name === "write" || name === "edit" || name === "notebook_edit") &&
            typeof data.path === "string"
          )
            session.paths.add(data.path);
          if (name === "apply_patch" && Array.isArray(data.files))
            for (const file of data.files)
              if (isObject(file) && typeof file.path === "string") session.paths.add(file.path);
          if (worker) session.watchdog.clear();
        }
        break;
      }
      case "message.finished":
        if (!child && !worker && !event.private && typeof event.text === "string")
          session.final = event.text.slice(0, 1500);
        break;
      case "error":
        if (event.code === "provider_failed" || event.code === "provider_limit")
          this.incident(workspace, id, session, "provider", String(event.message));
        if (event.code === "run_failed") finish("failed", String(event.message));
        break;
      case "session.finished": {
        if (child) break;
        if (worker) {
          session.worker = false;
          session.watchdog.clear();
          break;
        }
        session.running = false;
        if (session.worker) break;
        const { stopReason, summary } = Result.parse(event.result);
        finish(
          ["end", "done"].includes(stopReason)
            ? "finished"
            : stopReason === "stopped"
              ? "stopped"
              : "failed",
          session.final || summary.slice(0, 1500),
        );
        break;
      }
    }
  }
}
