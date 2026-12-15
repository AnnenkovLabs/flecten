import { expect, test } from "bun:test";
import { Checkpoints } from "../../ui/src/lib/run/checkpoints.svelte";
import type { AgentCheckpoint, AgentCommand, AgentEvent } from "../../ui/src/lib/types";

test("failed snapshot refresh is distinct from an empty list and cannot leak across project changes", async () => {
  const originalWindow = globalThis.window;
  let session = "one";
  const requests: string[] = [];
  const listeners = new Set<(event: AgentEvent) => void>();
  const snapshot: AgentCheckpoint = {
    id: "saved",
    sessionId: session,
    label: "Edit notes",
    tool: "edit",
    createdAt: new Date().toISOString(),
    files: [{ path: "notes.md" }],
    bytes: 41,
  };
  globalThis.window = {
    desktop: {
      agent: {
        onEvent(listener: (event: AgentEvent) => void) {
          listeners.add(listener);
          return () => listeners.delete(listener);
        },
        send(command: AgentCommand) {
          if (command.type === "checkpoint.list") requests.push(command.requestId);
        },
      },
    },
  } as unknown as Window & typeof globalThis;
  function reply(index: number, ok: boolean, checkpoints: AgentCheckpoint[] = []) {
    const requestId = requests[index];
    if (!requestId) throw new Error("Missing checkpoint request");
    for (const listener of listeners) listener({ type: "response", requestId, ok, checkpoints });
  }
  try {
    const history = new Checkpoints({ sessionId: () => session, onRestored: () => {} });
    const stale = history.refresh();
    const latest = history.refresh();
    expect(history.status).toBe("loading");
    reply(1, true, [snapshot]);
    await latest;
    reply(0, true);
    await stale;
    expect(history.status).toBe("ready");
    expect(history.list).toEqual([snapshot]);

    const failure = history.refresh();
    reply(2, false);
    await failure;
    expect(history.status).toBe("error");
    expect(history.list).toEqual([snapshot]);

    session = "two";
    const changed = history.refresh();
    reply(3, false);
    await changed;
    expect(history.status).toBe("error");
    expect(history.list).toEqual([]);

    const previousProject = history.refresh();
    history.reset();
    reply(4, true, [snapshot]);
    await previousProject;
    expect(history.status).toBe("ready");
    expect(history.list).toEqual([]);
    expect(listeners.size).toBe(0);
  } finally {
    globalThis.window = originalWindow;
  }
});
