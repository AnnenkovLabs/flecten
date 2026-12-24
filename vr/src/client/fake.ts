import type { ActiveAccessMode } from "../../../shared/access-mode";
import { DifficultySchema } from "../../../shared/difficulty";
import { ModelChoiceSchema } from "../../../shared/model-choice";
import { FAKE_DEFAULT, FAKE_PROJECTS, FAKE_PROVIDERS, type FakeChat, fakeChats } from "./fake-data";
import { SCRIPT, type Step } from "./fake-script";
import type { LinkHandlers, Project, Transport, Wire } from "./types";

interface FakeProject {
  chats: Map<string, FakeChat>;
  accessMode: ActiveAccessMode;
  trustAccepted: boolean;
}

const projects = () =>
  new Map<string, FakeProject>(
    FAKE_PROJECTS.map(({ path }) => [
      path,
      { chats: fakeChats(), accessMode: "agent", trustAccepted: path !== "/demo/game" },
    ]),
  );

/** A scripted daemon for the test page and the tests: it speaks the same protocol, waits for the same commands. */
export function fakeTransport(
  script: readonly Step[] = SCRIPT,
  speed = 1,
): Transport & { sent: Record<string, unknown>[] } {
  const sent: Record<string, unknown>[] = [];
  const workspaces = projects();
  let reportedContext = false;

  function connect(project: Project, handlers: LinkHandlers) {
    const selected = workspaces.get(project.path);
    if (!selected) throw new Error("unknown project");
    const data = selected;
    const { chats } = data;
    let at = 0;
    let focused = "";
    let run: { chat: string; prompt: string; difficulty: string } | undefined;
    let timer: ReturnType<typeof setTimeout> | undefined;
    let closed = false;

    function info(chat?: FakeChat) {
      return {
        ...(chat?.choice ?? FAKE_DEFAULT),
        providers: FAKE_PROVIDERS,
        accessMode: data.accessMode,
        trustRequired: project.path === "/demo/game",
        trustAccepted: data.trustAccepted,
        projectRoot: project.path,
        cwd: project.path,
      };
    }

    function message(event: Wire): void {
      if (!closed) handlers.message(event);
    }

    function ensure(id: string): FakeChat {
      const existing = chats.get(id);
      if (existing) return existing;
      const chat = { id, title: "", running: false, updated: new Date(), events: [] };
      chats.set(id, chat);
      return chat;
    }

    function play(event: Wire, id: string): void {
      const chat = chats.get(id);
      if (chat) {
        if (event.type === "session.started" && !event.internal) chat.running = true;
        if (event.type === "session.finished") chat.running = false;
        if (!event.internal) chat.events.push(event);
      }
      message({ sessionId: id, ...event });
    }

    function step(): void {
      const next = script[at];
      if (!next || "until" in next) return;
      timer = setTimeout(() => {
        at++;
        const event = next.message;
        const active = run;
        const id = active?.chat ?? focused;
        play(
          active && event.type === "session.started" && !event.internal
            ? { ...event, prompt: active.prompt, difficulty: active.difficulty }
            : event,
          id,
        );
        step();
      }, next.wait / speed);
    }

    function send(command: Record<string, unknown>): void {
      sent.push(command);
      const { type, requestId, sessionId } = command;
      const id = typeof command.id === "string" ? command.id : "";
      const target = typeof sessionId === "string" ? sessionId : focused;
      const reply = (fields: Record<string, unknown> = {}) =>
        queueMicrotask(() => message({ type: "response", requestId, ok: true, ...fields }));
      const fail = (error: string) =>
        queueMicrotask(() => message({ type: "response", requestId, ok: false, error }));
      const status = () => queueMicrotask(() => message({ type: "status", ...info() }));
      const context = (chat: FakeChat, used: number) => {
        chat.context = used;
        queueMicrotask(() =>
          message({ type: "context.usage", sessionId: chat.id, used, window: 100 }),
        );
      };

      switch (type) {
        case "voice.speak":
          return void fail("speech is off");
        case "sessions.list": {
          const query = typeof command.query === "string" ? command.query.toLowerCase() : "";
          const offset = typeof command.offset === "number" ? command.offset : 0;
          const limit = typeof command.limit === "number" ? command.limit : 20;
          const sessions = Array.from(chats.values())
            .reverse()
            .filter(({ title }) => title.toLowerCase().includes(query))
            .slice(offset, offset + limit)
            .map(({ id, title, running, updated }) => ({
              id,
              title,
              running,
              updatedAt: updated.toISOString(),
            }));
          return void reply({ sessions });
        }
        case "sessions.get":
          return void reply({ events: chats.get(id)?.events ?? [], messageVersions: [] });
        case "sessions.rename": {
          const chat = chats.get(id);
          if (!chat || typeof command.title !== "string") return void fail("unknown session");
          chat.title = command.title;
          return void reply({ session: { id, title: chat.title, running: chat.running } });
        }
        case "sessions.fork": {
          const source = chats.get(id);
          if (!source) return void fail("unknown session");
          const copy = ensure(`s_${crypto.randomUUID()}`);
          Object.assign(copy, {
            ...source,
            id: copy.id,
            running: false,
            events: [...source.events],
          });
          return void reply({ session: { id: copy.id, title: copy.title, running: false } });
        }
        case "sessions.delete": {
          if (command.confirm !== true || chats.get(id)?.running || !chats.delete(id))
            return void fail("cannot delete session");
          return void reply({ id });
        }
        case "files.list":
          return void reply({ files: ["src/shop/checkout.ts", "src/shop/queue.ts"] });
        case "dictionary.list":
          return void reply({ dictionary: { entries: [{ term: "Flecten", aliases: [] }] } });
        case "status": {
          if (typeof sessionId === "string") {
            focused = sessionId;
            const chat = chats.get(sessionId);
            reply({
              info: { ...info(chat), sessionId },
              state: { sessionId, running: chat?.running ?? false, approvals: [] },
            });
          } else reply();
          return void status();
        }
        case "model.set": {
          const choice = ModelChoiceSchema.safeParse(command);
          const provider = FAKE_PROVIDERS.find(({ id }) => id === choice.data?.provider);
          if (!choice.success || !provider || !Object.hasOwn(provider.models, choice.data.model))
            return void fail("unknown model");
          const chat = ensure(target);
          chat.choice = choice.data;
          queueMicrotask(() =>
            message({ type: "model.selected", sessionId: target, ...choice.data }),
          );
          reply({ info: { ...info(chat), sessionId: target } });
          return void status();
        }
        case "access.set":
          if (command.mode === "agent" || command.mode === "confirm" || command.mode === "full")
            data.accessMode = command.mode;
          else return void fail("unknown access mode");
          reply({ info: info() });
          return void status();
        case "trust.accept":
        case "trust.reject":
          data.trustAccepted = type === "trust.accept";
          reply({ info: info() });
          return void status();
        case "context.compact": {
          const chat = chats.get(target);
          if (!chat?.context) return void reply({ compacted: false });
          if (chat.running) return void reply({ scheduled: true });
          context(chat, 12);
          return void reply({ compacted: true });
        }
        case "stop": {
          if (run?.chat === target) clearTimeout(timer);
          play(
            { type: "session.finished", result: { pass: false, stopReason: "cancelled" } },
            target,
          );
          return void reply();
        }
        case "run": {
          const prompt = typeof command.prompt === "string" ? command.prompt : "";
          const difficulty = DifficultySchema.safeParse(command.difficulty).data ?? "standard";
          const chat = ensure(target);
          if (!chat.title) chat.title = prompt.trim().slice(0, 72);
          run = { chat: target, prompt, difficulty };
          if (!reportedContext) {
            reportedContext = true;
            context(chat, 43);
          }
          break;
        }
        case "steer":
          if (typeof command.text === "string")
            play({ type: "steer.applied", text: command.text }, target);
          break;
      }
      reply();
      const waiting = script[at];
      if (
        waiting &&
        "until" in waiting &&
        (waiting.until === type || (type === "steer" && waiting.until === "run"))
      ) {
        at++;
        step();
      }
    }

    queueMicrotask(() => {
      if (closed) return;
      handlers.state("online");
      timer = setTimeout(step, 0);
    });
    return {
      send,
      picture: (chat: string, id: string) => `/fake/${chat}/${id}`,
      close() {
        closed = true;
        clearTimeout(timer);
      },
    };
  }

  return {
    sent,
    paired: async () => true,
    pair: async () => {},
    projects: async () => FAKE_PROJECTS,
    connect: async (project, handlers) => connect(project, handlers),
  };
}
