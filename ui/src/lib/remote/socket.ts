import { z } from "zod";
import { t } from "../i18n.svelte";
import type { AgentCommand, AgentEvent } from "../types";
import { openWorkspace, session, type Workspace } from "./api";
import { remote } from "./state.svelte";

const frameSchema = z.object({
  cursor: z.number().optional(),
  message: z.looseObject({ type: z.string() }),
});
const helloSchema = z.object({ epoch: z.string(), cursor: z.number(), resumed: z.boolean() });
type Phase = typeof remote.phase;
/** The daemon closes a socket that sends more. */
const MAX_COMMAND_BYTES = 4 * 1024 * 1024;
type Command =
  AgentCommand | { type: "status"; forRestart: true; syncSessions: true; requestId: string };
interface Waiting {
  id: string | undefined;
  line: string;
  /** Once true, the daemon may already have it, so it goes out marked as a repeat. */
  written: boolean;
}

function delay(failures: number) {
  return (0.5 + Math.random() / 2) * Math.min(30000, 1000 * 2 ** failures);
}

export function connect(
  workspace: Workspace,
  client: string,
  emit: (event: AgentEvent) => void,
  report: (phase: Phase) => void,
) {
  let socket: WebSocket | undefined;
  let failures = 0;
  let ready = false;
  let closed = false;
  let generation = 0;
  let retry: ReturnType<typeof setTimeout>;
  let watchdog: ReturnType<typeof setTimeout>;
  let last = Date.now();
  let after =
    workspace.state === "starting"
      ? `${remote.session?.daemon.epoch}-${workspace.bootCursor}`
      : null;
  /** Commands without a reply yet, in the order sent. */
  let waiting: Waiting[] = [];
  function write(entry: Waiting) {
    socket?.send(`{"command":${entry.line}${entry.written ? ',"again":true' : ""}}`);
    entry.written = true;
    // Nothing answers a command without an id.
    if (!entry.id) waiting.splice(waiting.indexOf(entry), 1);
  }
  /** Answers what can no longer arrive, so its caller gives the text back. */
  function fail(entries: Waiting[]) {
    const error = t("Connection error");
    for (const { id } of entries)
      if (id) emit({ type: "response", requestId: id, ok: false, error });
  }
  function visibility() {
    if (socket?.readyState === WebSocket.OPEN)
      socket.send(JSON.stringify({ remote: { visible: !document.hidden } }));
  }
  function watch() {
    clearTimeout(watchdog);
    if (!document.hidden) watchdog = setTimeout(replace, Math.max(0, 45000 - (Date.now() - last)));
  }
  function replace() {
    if (closed) return;
    const previous = socket;
    socket = undefined;
    previous?.close();
    ready = false;
    clearTimeout(watchdog);
    report(navigator.onLine ? "reconnecting" : "offline");
    void reopen();
  }
  function schedule() {
    ready = false;
    socket = undefined;
    clearTimeout(watchdog);
    report(!navigator.onLine || failures > 0 ? "offline" : "reconnecting");
    retry = setTimeout(reopen, delay(failures++));
  }
  async function reopen() {
    clearTimeout(retry);
    const current = ++generation;
    try {
      const auth = await session();
      if (current !== generation || !remote.session) return;
      if (auth.daemon.epoch !== remote.session.daemon.epoch || failures > 1) {
        await openWorkspace(workspace.cwd, workspace.projectless, workspace.location);
      }
      if (current !== generation || !remote.session) return;
      remote.session = auth;
      open();
    } catch {
      if (current === generation && remote.session) schedule();
    }
  }
  function renew() {
    failures = 0;
    replace();
  }
  function wake() {
    if (!ready || Date.now() - last >= 45000) renew();
    else watch();
  }
  function changed() {
    visibility();
    if (!document.hidden) wake();
    else clearTimeout(watchdog);
  }
  function open() {
    const url = new URL(
      `/api/workspaces/${encodeURIComponent(workspace.id)}/socket`,
      location.href,
    );
    url.protocol = location.protocol === "https:" ? "wss:" : "ws:";
    url.searchParams.set("client", client);
    if (after) url.searchParams.set("after", after);
    const ws = new WebSocket(url, "flecten.v1");
    socket = ws;
    last = Date.now();
    watch();
    ws.onopen = () => {
      if (socket === ws) visibility();
    };
    ws.onclose = () => {
      if (socket === ws) schedule();
    };
    let epoch = "";
    ws.onmessage = (event) => {
      if (socket !== ws) return;
      let frame: z.infer<typeof frameSchema>;
      try {
        frame = frameSchema.parse(JSON.parse(event.data));
      } catch {
        ws.close();
        return;
      }
      last = Date.now();
      watch();
      const { message, cursor } = frame;
      if (message.type === "stream.hello") {
        const hello = helloSchema.parse(message);
        const gap = after !== null && !hello.resumed;
        epoch = hello.epoch;
        if (!hello.resumed) after = `${epoch}-${hello.cursor}`;
        ready = true;
        failures = 0;
        report("live");
        if (gap) {
          // The daemon that knew these is gone or has forgotten them: a repeat could run one twice.
          // Before the exit, which makes a view forget the message it is about to give back.
          fail(waiting.splice(0));
          emit({
            type: "agent.exit",
            code: null,
            message: "the connection to the core was interrupted",
            restarting: false,
          });
          return;
        }
        for (const entry of [...waiting]) write(entry);
        return;
      }
      if (message.type === "stream.error") {
        emit({ type: "error", code: "stream.error", message: String(message.message) });
        return;
      }
      if (cursor !== undefined) after = `${epoch}-${cursor}`;
      if (message.type === "response")
        waiting = waiting.filter((entry) => entry.id !== message.requestId);
      report("live");
      emit(message as AgentEvent);
    };
  }
  document.addEventListener("visibilitychange", changed);
  // A network that came back may have left the old socket dead without a close frame.
  window.addEventListener("online", renew);
  window.addEventListener("pageshow", wake);
  open();
  return {
    send(command: Command) {
      const id = "requestId" in command ? command.requestId : undefined;
      const entry = { id, line: JSON.stringify(command), written: false };
      if (new Blob([entry.line]).size > MAX_COMMAND_BYTES - 32) {
        // Later, because a caller that is still sending cannot take its answer yet.
        queueMicrotask(() => fail([entry]));
        return;
      }
      waiting.push(entry);
      if (ready && socket?.readyState === WebSocket.OPEN) write(entry);
    },
    /** Its caller gave up, so it must not arrive after all. */
    forget(requestId: string) {
      waiting = waiting.filter((entry) => entry.id !== requestId);
    },
    close() {
      closed = true;
      generation++;
      clearTimeout(retry);
      clearTimeout(watchdog);
      document.removeEventListener("visibilitychange", changed);
      window.removeEventListener("online", renew);
      window.removeEventListener("pageshow", wake);
      socket?.close(1000);
      socket = undefined;
      fail(waiting.splice(0));
    },
  };
}
