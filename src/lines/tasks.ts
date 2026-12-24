import { realpath } from "node:fs/promises";
import { basename, dirname } from "node:path";
import { z } from "zod";
import { AtlasUnfinishedSchema } from "../../shared/atlas";
import { readDaemonRecord } from "../../shared/daemon-protocol.cjs";
import type { LinesTask } from "../../shared/lines";
import { readProjectIndex } from "../../shared/project-index.cjs";
import { type ServerComputer, ServerComputerSchema } from "../../shared/server";
import { DaemonClient } from "../daemon/client";
import { commandTimeout } from "../daemon/command-check";
import { DaemonError } from "../daemon/problem";
import { summarySchema } from "../store/events/index";
import { action } from "./actions";
import { inspectApproval } from "./approval-risk";
import { personMessages } from "./attachments";
import { identifier, iso } from "./files";
import { withCodeRules } from "./github/rules";
import { requireFields } from "./github/writing";
import type { Ledger } from "./ledger";
import { Queued, queuedOperation, startQueued } from "./queue";
import type { Delegate, TaskRequest } from "./task-requests";
import { createSandbox, finishedSandbox } from "./task-sandbox";
import { changedFiles, Message, pendingOf, Status } from "./task-status";

const required = z.string().min(1);

/** What each operation cannot do without; the ones not listed need nothing. */
const NEEDS: Partial<Record<z.infer<typeof TaskRequest>["operation"], string[]>> = {
  status: ["project", "sessionId"],
  steer: ["project", "sessionId", "text"],
  continue: ["project", "sessionId"],
  stop: ["project", "sessionId"],
  answer: ["project", "sessionId", "questionId", "answers"],
  approve: ["project", "sessionId", "approvalId", "decision"],
  apply: ["project", "sandboxId"],
};

export function inScope(book: Ledger, path: string) {
  return book.line.projects === null || book.line.projects.includes(path);
}
export class Tasks {
  readonly profile;
  /** Tasks waiting for the computer of their project to come online, oldest first. */
  readonly queue;
  constructor(
    readonly book: Ledger,
    private books: () => Ledger[],
    private pauseWatches: () => Promise<void>,
    readonly renamed: (project: string, from: string, to: string) => Promise<void>,
  ) {
    this.profile = dirname(dirname(book.files.root));
    this.queue = book.files.read("queue.json", Queued.array(), []);
  }

  private get client() {
    const record = readDaemonRecord(this.profile);
    if (!record) throw new Error("The daemon is not running.");
    return new DaemonClient(record);
  }

  check(project: string, sessionId?: string, sandboxId?: string) {
    if (!inScope(this.book, project)) {
      const names = this.books()
        .filter((other) => inScope(other, project))
        .map((b) => b.line.name);
      throw new Error(
        "This project is not one of yours. It belongs to " + (names.join(", ") || "no line") + ".",
      );
    }
    const owner = this.books().find((b) =>
      b.tasks.some(
        (t) =>
          t.project === project &&
          ((sessionId && t.sessionId === sessionId) || (sandboxId && t.sandboxId === sandboxId)),
      ),
    );
    if (owner && owner !== this.book)
      throw new Error("This task was started by " + owner.line.name + ".");
  }

  /** Computers linked to this server and what they share; none on a daemon that is not a server. */
  async computers(signal: AbortSignal): Promise<ServerComputer[]> {
    try {
      const timeout = AbortSignal.any([signal, AbortSignal.timeout(20000)]);
      const reply = z
        .object({ computers: ServerComputerSchema.array() })
        .parse(await this.client.call("GET", "/v1/server/computers", undefined, timeout));
      return reply.computers;
    } catch (error) {
      if (error instanceof DaemonError && error.code === "not_found") return [];
      throw error;
    }
  }

  /** A shared project of a computer keeps its own path; a server project is made canonical. */
  async locate(project: string, signal: AbortSignal) {
    const computer = (await this.computers(signal)).find((c) =>
      c.projects.some((p) => p.path === project),
    );
    return { path: computer ? project : await realpath(project), computer };
  }

  async connect(project: string, signal: AbortSignal) {
    const client = this.client;
    const timeout = (type?: string) =>
      AbortSignal.any([signal, AbortSignal.timeout(commandTimeout(type, 20000))]);
    const { computer } = await this.locate(project, signal);
    if (computer) {
      this.check(project);
      if (!computer.online) throw new Error("Waiting for " + computer.name + " to come online.");
      return async (type: string, args: Record<string, unknown> = {}) => {
        const result = z
          .looseObject({ ok: z.boolean(), error: z.string().optional() })
          .parse(
            await client.call(
              "POST",
              "/v1/server/calls",
              { project, command: { type, ...args } },
              timeout(type),
            ),
          );
        if (!result.ok) throw new Error(String(result.error));
        return result;
      };
    }
    const workspace = await client.open(project, false, timeout());
    if (workspace.lines) throw new Error("Choose a project, not the Lines home.");
    this.check(workspace.cwd);
    return async (type: string, args: Record<string, unknown> = {}) => {
      const result = await client.send(workspace.id, { type, ...args }, timeout(type));
      if (!result.ok) throw new Error(String(result.error));
      return result;
    };
  }

  /** `base` is a commit of the project's repository the sandbox is cut from; the model never sets it. */
  async delegate(args: z.infer<typeof Delegate>, signal: AbortSignal, base?: string) {
    const { title } = args;
    this.check(args.project);
    const { path: project, computer } = await this.locate(args.project, signal);
    this.check(project);
    const { said, files } = personMessages(this.book.journal, args.attach);
    const prompt = withCodeRules(this.book.line, args.brief + said);
    const threadId = identifier(title, this.book.threads, 80);
    const thread = (sessionId: string, notes = "") => ({
      id: threadId,
      title,
      // The person reads the description; the brief is written for the task.
      description: "",
      notes: [args.brief.slice(0, 400), notes].filter(Boolean).join("\n\n"),
      waitingOn: "lines",
      status: "in_progress",
      task: { project, sessionId },
      source: { kind: "task", ref: project + "/" + sessionId, quote: title },
    });
    if (computer && !computer.online) {
      const reason = "Waiting for " + computer.name + " to come online";
      const sessionId = "queued_" + crypto.randomUUID();
      this.book.tasks.push({
        project,
        sessionId,
        title,
        state: "queued",
        threadId,
        startedAt: iso(),
        updatedAt: iso(),
      });
      this.queue.push({
        sessionId,
        project,
        title,
        prompt,
        sandbox: args.sandbox,
        ...(args.mode ? { mode: args.mode } : {}),
        threadId,
        computer: computer.name,
        createdAt: iso(),
      });
      await this.book.upsert(
        thread(sessionId, reason + "."),
        this.book.current?.background === false,
      );
      await Promise.all([this.book.save("tasks"), this.book.files.save("queue.json", this.queue)]);
      return { project, sessionId, threadId, state: "queued", reason };
    }
    const send = await this.connect(project, signal);
    const box = args.sandbox
      ? await createSandbox(this, project, { label: title, ...(base ? { base } : {}) }, signal)
      : undefined;
    const sessionId = box?.sessionId ?? "s_" + crypto.randomUUID();
    const result = { project, sessionId, ...(box ? { sandboxId: box.sandbox.id } : {}), threadId };
    const task: LinesTask = {
      ...result,
      title,
      state: "running",
      startedAt: iso(),
      updatedAt: iso(),
    };
    this.book.tasks.push(task);
    await this.book.upsert(thread(sessionId), this.book.current?.background === false);
    await this.book.save("tasks");
    try {
      await send("run", {
        prompt,
        sessionId,
        origin: "lines",
        mode: args.mode,
        // shortcut: files stay on this computer, a task on another one gets the text only. Upload them when that matters.
        attachments: computer ? [] : files,
      });
    } catch (error) {
      task.state = "failed";
      await this.book.save("tasks");
      throw error;
    }
    return result;
  }

  /** The sandbox of a finished task of this line, for publishing its work. */
  sandbox(project: string, sandboxId: string, signal: AbortSignal) {
    return finishedSandbox(this, project, sandboxId, signal);
  }

  /** Starts the queued tasks whose computer is online, oldest first. */
  startQueued(signal: AbortSignal) {
    return startQueued(this, signal);
  }

  async stopAll(signal: AbortSignal) {
    await this.pauseWatches();
    const running = this.book.tasks.filter((t) =>
      ["running", "waiting_answer", "waiting_approval"].includes(t.state),
    );
    const messages = await Promise.all(
      running.map(async (task) => {
        try {
          await this.perform(
            { operation: "stop", project: task.project, sessionId: task.sessionId },
            signal,
          );
          return "Stopped " + task.title;
        } catch (error) {
          return "Could not stop " + task.title + ": " + String(error);
        }
      }),
    );
    return messages.join("\n") || "No active tasks.";
  }

  async assess(task: LinesTask, approvalId: string, signal: AbortSignal) {
    const send = await this.connect(task.project, signal);
    return inspectApproval(send, task.sessionId, approvalId, task);
  }

  /** What the tasks of this line really wait on, so the inbox survives a restart. */
  async pending(signal: AbortSignal) {
    const waiting = this.book.tasks.filter(
      (t) => t.state === "waiting_approval" || t.state === "waiting_answer",
    );
    const found = await Promise.allSettled(
      waiting.map(async (task) => {
        const send = await this.connect(task.project, signal);
        const status = Status.parse(await send("status", { sessionId: task.sessionId }));
        return pendingOf(status).map((request) => ({ task, request }));
      }),
    );
    return found.flatMap((result) => (result.status === "fulfilled" ? result.value : []));
  }

  async perform(
    input: z.infer<typeof TaskRequest>,
    signal: AbortSignal,
    person = false,
  ): Promise<string> {
    const { operation, sessionId, project } = input;
    if (operation === "stop" && input.all) return this.stopAll(signal);
    requireFields(operation, input, NEEDS[operation] ?? []);
    const saved = readProjectIndex(this.profile).projects.filter(
      (p) => inScope(this.book, p.path) && p.path !== dirname(this.book.files.root),
    );
    const computers = (await this.computers(signal)).flatMap((c) =>
      c.projects.filter((p) => inScope(this.book, p.path)).map((p) => ({ ...p, computer: c })),
    );
    if (operation === "projects")
      return (
        [
          ...saved.map((p) => "- " + p.name + ": " + p.path + " (server)"),
          ...computers.map(
            (p) =>
              "- " +
              p.name +
              ": " +
              p.path +
              " (on " +
              p.computer.name +
              ", " +
              (p.computer.online ? "online" : "offline") +
              ")",
          ),
        ].join("\n") || "None."
      );
    if (project) this.check(project);
    if (operation === "unfinished" || operation === "list") {
      const open = (
        await this.client.workspaces(AbortSignal.any([signal, AbortSignal.timeout(20000)]))
      ).filter((w) => !w.lines && !w.projectless && inScope(this.book, w.cwd));
      const online = computers.filter((p) => p.computer.online).map((p) => p.path);
      const paths =
        operation === "unfinished"
          ? [...open.map((w) => w.cwd), ...online]
          : project
            ? [project]
            : [...new Set([...saved.map((p) => p.path), ...open.map((w) => w.cwd), ...online])];
      const rows = await Promise.all(
        paths.map(async (path) => {
          const send = await this.connect(path, signal);
          if (operation === "unfinished") {
            const items = AtlasUnfinishedSchema.array().parse(
              (await send("atlas.unfinished")).items,
            );
            return items.map(
              (i) => `- ${path}: ${i.title} (${i.sessionId}, ${i.state}) ${i.where}`,
            );
          }
          const sessions = summarySchema.array().parse((await send("sessions.list")).sessions);
          return sessions.map((s) => {
            const owner = this.books().find((b) =>
              b.tasks.some((t) => t.project === path && t.sessionId === s.id),
            );
            const task = owner?.tasks.find((t) => t.project === path && t.sessionId === s.id);
            const title =
              (task?.title ?? s.title) +
              (owner && owner !== this.book ? " (started by " + owner.line.name + ")" : "");
            return (
              "| " +
              [
                path,
                title,
                s.id,
                task?.state ?? (s.running ? "running" : (s.stopReason ?? "idle")),
                s.updatedAt,
                task?.sandboxId ?? "",
              ].join(" | ") +
              " |"
            );
          });
        }),
      );
      return (
        (operation === "list"
          ? "| Project | Title | Session id | State | Last activity | Sandbox id |\n|---|---|---|---|---|---|\n"
          : "") + rows.flat().join("\n")
      );
    }
    const path = (await this.locate(required.parse(project), signal)).path;
    this.check(path);
    if (operation !== "status") this.check(path, sessionId, input.sandboxId);
    const queued = this.queue.find((q) => q.project === path && q.sessionId === sessionId);
    if (queued) return queuedOperation(this.book, this.queue, queued, operation);
    const send = await this.connect(path, signal);
    if (operation === "apply") {
      const reply = await send("sandboxes.apply", {
        id: required.parse(input.sandboxId),
        includePatch: true,
      });
      const result = z
        .object({
          applied: z.boolean(),
          detail: z.string().optional(),
          patch: z.string().optional(),
          repo: z.string().optional(),
        })
        .parse(reply.apply);
      if (result.applied)
        await action(
          this.book,
          path,
          "Applied sandbox " + input.sandboxId + " in " + path,
          { op: "apply", data: { project: result.repo, patch: result.patch } },
          {
            act: "sandbox.applied",
            title:
              this.book.tasks.find((t) => t.sandboxId === input.sandboxId)?.title ?? basename(path),
            project: path,
          },
        );
      return result.applied ? "Applied." : (result.detail ?? "Not applied.");
    }
    required.parse(sessionId);
    const task = this.book.tasks.find((t) => t.project === path && t.sessionId === sessionId);
    switch (operation) {
      case "status": {
        const { state } = Status.parse(await send("status", { sessionId }));
        const history = Message.array().parse(
          (await send("sessions.get", { id: sessionId })).events,
        );
        const last =
          history.findLast((e) => e.type === "message.finished" && !e.private)?.text ?? "";
        const states = [state.sessionState, state.worker?.state];
        return [
          `Phase: ${state.phase ?? state.sessionState?.phase}, running: ${state.running || !!state.worker?.running}`,
          ...states.flatMap(
            (s) =>
              s?.approvals.map((a) => `Approval ${a.id}: ${a.tool} ${a.target} ${a.reason}`) ?? [],
          ),
          ...states.flatMap(
            (s) =>
              s?.questions?.flatMap((q) =>
                q.questions.map(
                  (item) =>
                    `Question ${q.id} / ${item.id}: ${item.question} (${item.options.map((o) => o.label).join(", ")})`,
                ),
              ) ?? [],
          ),
          "Watchdog: " +
            (state.worker?.watchdog.map((w) => w.kind + " " + w.incidentId).join(", ") || "clear"),
          "Last message: " + last.slice(0, 600),
          "Changed files: " + changedFiles(history),
        ].join("\n");
      }
      case "steer":
        await send("steer", { sessionId, text: input.text });
        break;
      case "continue":
        await send("run", {
          sessionId,
          prompt: input.text || task?.title || "Continue",
          continuation: !input.text,
          origin: "lines",
        });
        break;
      case "stop":
        await send("stop", { sessionId, mode: "force" });
        break;
      case "approve": {
        const id = required.parse(input.approvalId);
        // The person answers through the inbox; a line only answers its own tasks, and only
        // routine approvals unless the person started this turn.
        const live = person
          ? undefined
          : await inspectApproval(send, required.parse(sessionId), id, task);
        if (!person && !task) throw new Error("This task was not started by this line.");
        if (live?.critical && this.book.current?.background !== false)
          throw new Error("This approval needs the person's decision. Ask them first.");
        await send("approval.respond", {
          sessionId,
          id,
          decision: input.decision,
          feedback: input.feedback,
        });
        if (live?.approval && input.decision !== "deny")
          await action(
            this.book,
            path,
            "Approved " + live.approval.tool + " " + live.approval.target,
            undefined,
            {
              act: "task.approved",
              title: task?.title ?? basename(path),
              note: live.approval.target || live.approval.tool,
              project: path,
            },
          );
        break;
      }
      case "answer":
        await send("question.respond", {
          sessionId,
          id: required.parse(input.questionId),
          answers: input.answers,
        });
        break;
    }
    if (task) {
      task.state = operation === "stop" ? "stopped" : "running";
      task.updatedAt = iso();
      await this.book.save("tasks");
    }
    return "Sent.";
  }
}
