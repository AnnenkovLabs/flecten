import { z } from "zod";
import { harnessServices } from "../core/services/contracts";
import type { Services } from "../core/services/registry";
import type {
  EventEnvelope,
  ForkSessionOptions,
  SessionListOptions,
  StorageRequest,
} from "../core/services/storage";
import type { SessionOptions } from "../core/session/session";
import type { Event } from "../core/types";
import type { PermissionEngine } from "../security/permissions";
import type { SkillActivations } from "../skills/tool";
import { loadSessionMedia, saveSessionMedia } from "../store/attachments";
import { projectBranches } from "../store/events/branches";
import { envelopeSchema, readTolerant } from "../store/events/envelope";
import {
  assertSessionId,
  deleteSession,
  forkSession,
  listSessions,
  renameSession,
  summarySchema,
} from "../store/events/index";
import { eventSchema } from "../store/events/read";
import { sessionPaths } from "../store/paths";
import { saveQueue } from "../store/queue";
import { originFields } from "./line-origin";
import { redactSecrets } from "./provider-secrets";
import { SessionLogs } from "./session-logs";
import { sessionPages } from "./session-pages";
import { sessionModelHistory } from "./session-replay";

/** Every product read/write uses the same backend, including replay and recovery. */
export class SessionStorage {
  readonly logs: SessionLogs;
  constructor(
    readonly cwd: string,
    readonly secrets: () => readonly string[],
    readonly services: () => Services,
    readonly prepare: () => Promise<void>,
  ) {
    this.logs = new SessionLogs(cwd, secrets);
  }
  sessionFiles(skillActivations: SkillActivations, permissions: PermissionEngine) {
    const cwd = this.cwd;
    return {
      pages: sessionPages(cwd, this, this.secrets),
      readJournal: (id) => this.read(id),
      logDir: (sessionId) => sessionPaths(cwd, sessionId).logs,
      loadHistory: (sessionId) =>
        sessionModelHistory(cwd, sessionId, skillActivations, this, permissions),
      saveMedia: (sessionId, parts) => saveSessionMedia(cwd, sessionId, parts),
      loadMedia: (sessionId, refs) => loadSessionMedia(cwd, sessionId, refs),
      saveQueue: (sessionId, queue) => saveQueue(cwd, sessionId, queue),
      onEvent: (event) => this.persist(event),
    } satisfies Partial<SessionOptions>;
  }
  readonly #local = async (request: StorageRequest, damaged?: () => void): Promise<unknown> => {
    switch (request.operation) {
      case "append":
        await this.logs.persist(request.event);
        return null;
      case "read": {
        const result = await readTolerant(sessionPaths(this.cwd, request.sessionId).events);
        if (result.corrupt.length) damaged?.();
        return result.envelopes;
      }
      case "list":
        return listSessions(this.cwd, request.options);
      case "rename":
        // A chat is announced before its first event is on disk, and may be named at once.
        await this.logs.written(request.sessionId);
        return renameSession(this.cwd, request.sessionId, request.title, request.source);
      case "delete":
        return deleteSession(this.cwd, request.sessionId);
      case "fork":
        return forkSession(this.cwd, request.sessionId, request.options);
    }
  };
  async #call<T>(request: StorageRequest, schema: z.ZodType<T>, damaged?: () => void): Promise<T> {
    await this.prepare();
    if ("sessionId" in request) assertSessionId(request.sessionId);
    const services = this.services();
    const local = (input: StorageRequest) => this.#local(input, damaged);
    if (!services.has(harnessServices.storage)) return (await local(request)) as T;
    const result = await services.invoke(harnessServices.storage, local, request);
    return schema.parse(result);
  }
  async persist(event: Event): Promise<void> {
    const safe = JSON.parse(redactSecrets(JSON.stringify(event), this.secrets())) as Event;
    await this.#call({ operation: "append", event: safe }, z.null());
  }
  async envelopes(sessionId: string, damaged?: () => void): Promise<EventEnvelope[]> {
    const value = await this.#call(
      { operation: "read", sessionId },
      z.array(
        envelopeSchema.extend({
          schemaVersion: z.number().int().nonnegative(),
          event: eventSchema,
        }),
      ),
      damaged,
    );
    let sequence = -1;
    for (const item of value) {
      if (item.sessionId !== sessionId || item.seq <= sequence)
        throw new Error("Storage returned an invalid journal order or session");
      sequence = item.seq;
    }
    return value as EventEnvelope[];
  }
  async read(sessionId: string): Promise<(Event & { timestamp?: number })[]> {
    return projectBranches(await this.envelopes(sessionId)).envelopes.flatMap(
      ({ event, ts, schemaVersion }) => {
        const parsed = eventSchema.safeParse(event);
        if (!parsed.success) return [];
        return [
          {
            ...parsed.data,
            ...originFields(event),
            ...(schemaVersion > 0 ? { timestamp: Date.parse(ts) } : {}),
          } as Event,
        ];
      },
    );
  }
  list(options: SessionListOptions = {}) {
    return this.#call({ operation: "list", options }, z.array(summarySchema));
  }
  rename(sessionId: string, title: string, source: "user" | "auto" = "user") {
    return this.#call(
      { operation: "rename", sessionId, title: redactSecrets(title, this.secrets()), source },
      summarySchema,
    );
  }
  delete(sessionId: string) {
    return this.#call(
      { operation: "delete", sessionId },
      z.object({ id: z.string(), trash: z.string() }),
    );
  }
  fork(sessionId: string, options: ForkSessionOptions = {}) {
    return this.#call({ operation: "fork", sessionId, options }, summarySchema);
  }
  indexed() {
    return this.logs.indexed();
  }
  close(sessionId: string) {
    return this.logs.close(sessionId);
  }
  closeAll() {
    return this.logs.closeAll();
  }
}
