import { z } from "zod";
import type { AgentEvent } from "../contracts";
import { Fork, listChats, readConversation } from "./chat-history";
import { daemonTransport } from "./daemon";
import { State } from "./events";
import { createSetup } from "./setup";
import { backoff } from "./socket";
import { createTranslator } from "./translate";
import type { Link, Project, Transport, VrAgent, Wire } from "./types";

const Response = z.looseObject({
  requestId: z.string(),
  ok: z.boolean(),
  error: z.unknown().optional(),
});
/** Speech and scenes wait for a model; everything else answers at once. */
const TIMEOUTS: Record<string, number> = {
  "voice.transcribe": 60000,
  "voice.speak": 45000,
  "voice.warm": 120000,
  // As long as the computer allows it, see `command_timeout` in daemon-core.
  "vr.scene": 125000,
};

/** Given up on by this side; any other error is the computer's own answer. */
class Aborted extends Error {
  constructor() {
    super("aborted");
  }
}

interface Pending {
  command: Record<string, unknown>;
  signal: AbortSignal;
  resolve(value: unknown): void;
  reject(error: Error): void;
}

export interface Memory {
  getItem(key: string): string | null;
  setItem(key: string, value: string): void;
}

const newChat = () => `s_${crypto.randomUUID()}`;

export function createAgent(
  transport: Transport = daemonTransport(),
  memory: Memory | undefined = globalThis.localStorage,
): VrAgent {
  const listeners = new Set<(event: AgentEvent) => void>();
  const pending = new Map<string, Pending>();
  const emit = (event: AgentEvent) => {
    for (const listener of listeners) listener(event);
  };
  let link: Link | undefined;
  let project: Project | undefined;
  let chat = newChat();
  let focus = new AbortController();
  let workspace = new AbortController();
  let wasOffline = false;
  const translator = createTranslator(emit, (sessionId, id) => link?.picture(sessionId, id) ?? "");
  const setup = createSetup(
    command,
    () => ({ id: chat, signal: focus.signal, workspaceSignal: workspace.signal }),
    memory,
    () => emit({ type: "setup" }),
  );

  function command<T>(
    type: string,
    fields: Record<string, unknown> = {},
    signal?: AbortSignal,
  ): Promise<T> {
    const active = link;
    if (!active) return Promise.reject(new Error("not connected"));
    const requestId = (fields.clientId as string | undefined) ?? crypto.randomUUID();
    const message = { ...fields, type, requestId };
    const stop = AbortSignal.any([
      AbortSignal.timeout(TIMEOUTS[type] ?? 30000),
      ...(signal ? [signal] : []),
    ]);
    return new Promise<T>((resolve, reject) => {
      const done = () => {
        pending.delete(requestId);
        stop.removeEventListener("abort", aborted);
      };
      const aborted = () => {
        done();
        reject(new Aborted());
      };
      if (stop.aborted) return reject(new Aborted());
      stop.addEventListener("abort", aborted);
      pending.set(requestId, {
        command: message,
        signal: stop,
        resolve: (value) => {
          done();
          resolve(value as T);
        },
        reject: (error) => {
          done();
          reject(error);
        },
      });
      active.send(message, stop);
    });
  }

  function receive(message: Wire): void {
    if (message.type !== "response") {
      setup.event(message);
      translator.event(message);
      return;
    }
    const response = Response.safeParse(message);
    if (!response.success) return;
    const waiting = pending.get(response.data.requestId);
    if (response.data.ok) waiting?.resolve(response.data);
    else waiting?.reject(new Error(String(response.data.error)));
  }

  async function restore(): Promise<void> {
    const { signal } = focus;
    const state = State.safeParse(await setup.restore());
    if (state.success && !signal.aborted) translator.restore(state.data);
  }

  async function openChat(id: string | undefined): Promise<void> {
    focus.abort();
    focus = new AbortController();
    const { signal } = focus;
    chat = id ?? newChat();
    setup.focus(chat, id === undefined);
    translator.focus(chat);
    if (project) memory?.setItem(`vr.chat.${project.path}`, chat);
    try {
      await restore();
    } finally {
      if (!signal.aborted) setup.opened();
    }
  }

  /** Only the last project asked for takes over. */
  let asked = 0;

  async function open(path: string): Promise<void> {
    const turn = ++asked;
    const found = (await transport.projects()).find((one) => one.path === path);
    if (!found) throw new Error("unknown project");
    if (!link) emit({ type: "connection", state: "connecting" });
    const next = new AbortController();
    const { signal } = next;
    const connected = await transport.connect(found, {
      message: (message) => {
        if (!signal.aborted) receive(message);
      },
      state(state) {
        if (signal.aborted) return;
        emit({ type: "connection", state });
        // A run that was sent but not acknowledged goes again; the daemon drops the repeat by clientId.
        if (state === "online" && wasOffline)
          for (const one of pending.values())
            if (one.command.type === "run") link?.send(one.command, one.signal);
        wasOffline = state === "offline";
      },
      gap: () => {
        if (!signal.aborted) void restore().catch(() => {});
      },
    });
    if (turn !== asked) {
      connected.close();
      return;
    }
    // The old project stays connected until here, so a project that does not open costs nothing.
    link?.close();
    workspace.abort();
    workspace = next;
    focus.abort();
    setup.resetWorkspace();
    for (const one of [...pending.values()]) one.reject(new Error("project changed"));
    wasOffline = false;
    link = connected;
    project = found;
    memory?.setItem("vr.project", path);
    const last = memory?.getItem(`vr.chat.${path}`) ?? undefined;
    await openChat(last).catch(() => {});
  }

  /** False when the computer has no project open. */
  async function connect(): Promise<boolean> {
    const projects = await transport.projects();
    const last = memory?.getItem("vr.project");
    const pick = projects.find((one) => one.path === last) ?? projects[0];
    if (pick) await open(pick.path);
    return pick !== undefined;
  }

  let retry: ReturnType<typeof setTimeout> | undefined;

  /** Until a project is open: the computer may be off, or have none to offer yet. */
  async function reach(failures = 0): Promise<void> {
    clearTimeout(retry);
    if (link) return;
    try {
      if (!(await transport.paired())) return emit({ type: "connection", state: "unpaired" });
      if (await connect()) return;
      emit({ type: "connection", state: "empty" });
    } catch {
      emit({ type: "connection", state: "offline" });
    }
    if (!link) retry = setTimeout(() => void reach(failures + 1), backoff(failures));
  }

  async function pair(code: string): Promise<boolean> {
    try {
      await transport.pair(code);
    } catch {
      emit({ type: "connection", state: "unpaired" });
      return false;
    }
    // A link from before the pairing was lost cannot be kept.
    link?.close();
    link = undefined;
    await reach();
    return true;
  }

  /** Said while nothing was running; it opens the next request. */
  let first = "";

  return {
    on(listener) {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
    async start() {
      emit({ type: "connection", state: "connecting" });
      const address = typeof location === "undefined" ? undefined : new URL(location.href);
      const code = address && new URLSearchParams(address.hash.slice(1)).get("code");
      if (address && code) {
        // The code is single use and must not stay in the address.
        address.hash = "";
        history.replaceState(history.state, "", address);
        if (await pair(code)) return;
      }
      await reach();
    },
    pair,
    async hurry(text) {
      first = text;
      if (!translator.running) return;
      try {
        await command("steer", { sessionId: chat, voiceShare: 0, surface: "vr", text });
        first = "";
      } catch {
        // The run ended just now, so the words wait for the next one.
      }
    },
    async send(said, voiced) {
      const text = first ? `${first}\n\n${said}` : said;
      first = "";
      const difficulty = setup.difficulty();
      const message = { sessionId: chat, voiceShare: voiced ? 100 : 0, surface: "vr" };
      if (translator.running) {
        try {
          await command("steer", { ...message, text });
          return;
        } catch (error) {
          // Refused: the run ended between the sentence and the send. Given up on is not refused,
          // and the words may still have arrived.
          if (error instanceof Aborted) throw error;
        }
      }
      await command("run", { ...message, prompt: text, difficulty, clientId: crypto.randomUUID() });
    },
    async stop() {
      await command("stop", { sessionId: chat });
    },
    async answer(card, choice) {
      const reply = translator.answer(card, choice);
      if (!reply) return;
      try {
        await command(reply.command.type as string, reply.command);
      } catch (error) {
        reply.failed();
        throw error;
      }
    },
    projects: () => transport.projects(),
    open,
    openChat,
    setup: setup.setup,
    models: setup.models,
    setModel: setup.setModel,
    setLevel: setup.setLevel,
    setDifficulty: setup.setDifficulty,
    setAccess: setup.setAccess,
    compact: setup.compact,
    trust: setup.trust,
    async findChats(query, offset) {
      const trimmed = query.trim();
      const chats = await listChats(command, {
        limit: 21,
        offset,
        ...(trimmed && { query: trimmed }),
      });
      return { chats: chats.slice(0, 20), more: chats.length > 20 };
    },
    async rename(title) {
      const trimmed = title.trim().slice(0, 72);
      if (trimmed) await command("sessions.rename", { id: chat, title: trimmed });
    },
    async copyChat() {
      const { signal } = focus;
      const reply = Fork.safeParse(await command("sessions.fork", { id: chat }));
      if (reply.success && !signal.aborted) await openChat(reply.data.session.id);
    },
    async deleteChat() {
      const { signal } = focus;
      await command("sessions.delete", { id: chat, confirm: true });
      if (!signal.aborted) await openChat(undefined);
    },
    async conversation() {
      const { signal } = focus;
      const before = setup.difficulty();
      const { messages, difficulty } = await readConversation(command, chat, signal);
      if (!signal.aborted && difficulty && setup.difficulty() === before)
        setup.setDifficulty(difficulty);
      return messages;
    },
    command,
    changes: () => [...translator.work.changes.values()],
    current: () => ({ project, chat }),
  };
}
