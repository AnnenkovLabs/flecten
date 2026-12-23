import { z } from "zod";
import type { AgentCommand, AgentEvent } from "../types";
import { openWorkspace, session, type Workspace } from "./api";
import { remote } from "./state.svelte";

const frameSchema = z.object({
  cursor: z.number().optional(),
  message: z.looseObject({ type: z.string() }),
});
const helloSchema = z.object({ epoch: z.string(), cursor: z.number(), resumed: z.boolean() });
type Phase = typeof remote.phase;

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
  const queue: string[] = [];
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
  function wake() {
    if (!ready || Date.now() - last >= 45000) {
      failures = 0;
      replace();
    } else watch();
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
          queue.length = 0;
          emit({
            type: "agent.exit",
            code: null,
            message: "the connection to the core was interrupted",
            restarting: false,
          });
          return;
        }
        for (const line of queue.splice(0)) ws.send(line);
        return;
      }
      if (message.type === "stream.error") {
        emit({ type: "error", code: "stream.error", message: String(message.message) });
        return;
      }
      if (cursor !== undefined) after = `${epoch}-${cursor}`;
      report("live");
      emit(message as AgentEvent);
    };
  }
  document.addEventListener("visibilitychange", changed);
  window.addEventListener("online", wake);
  window.addEventListener("pageshow", wake);
  open();
  return {
    send(
      command:
        | AgentCommand
        | { type: "status"; forRestart: true; syncSessions: true; requestId: string },
    ) {
      const line = JSON.stringify({ command });
      if (ready && socket?.readyState === WebSocket.OPEN) socket.send(line);
      else queue.push(line);
    },
    close() {
      closed = true;
      generation++;
      clearTimeout(retry);
      clearTimeout(watchdog);
      document.removeEventListener("visibilitychange", changed);
      window.removeEventListener("online", wake);
      window.removeEventListener("pageshow", wake);
      socket?.close(1000);
      socket = undefined;
    },
  };
}
