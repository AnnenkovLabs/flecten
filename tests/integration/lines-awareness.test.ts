import { expect, test } from "bun:test";
import { mkdir, mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { linesHandlers } from "../../src/app/lines-handlers";
import { type AppService, createAppService } from "../../src/app/service";
import type { Event } from "../../src/core/types";
import { flectenSource } from "../../src/lines/source";
import type { ModelEvent } from "../../src/providers/types";
import { waitFor } from "../helpers/daemon";
import { scriptedProvider } from "../helpers/fake-provider";

test("a line reacts, sees what was just pressed, hears of an error once and reads Flecten's source", async () => {
  const profile = await mkdtemp(join(tmpdir(), "flecten-awareness-"));
  const home = join(profile, "lines");
  const outside = join(profile, "outside.txt");
  const keys = ["FLECTEN_PROFILE", "FLECTEN_CONFIG", "FLECTEN_LINES", "FLECTEN_TELEMETRY"] as const;
  const before = keys.map((key) => [key, process.env[key]] as const);
  let app: AppService | undefined;
  try {
    const config = join(profile, "config.json");
    await mkdir(home);
    await Bun.write(outside, "not for the line");
    await Bun.write(
      config,
      JSON.stringify({
        catalog: { autoRefresh: false },
        conversation: { enabled: false },
        permissions: { externalPath: "deny" },
      }),
    );
    Object.assign(process.env, {
      FLECTEN_PROFILE: profile,
      FLECTEN_CONFIG: config,
      FLECTEN_LINES: "1",
      FLECTEN_TELEMETRY: "0",
    });
    const call = (name: string, id: string, args: unknown): ModelEvent[] => [
      { type: "tool_call", id, name, args },
      { type: "done", reason: "tool_use" },
    ];
    const source = flectenSource() ?? "";
    expect(source).toBe(resolve(import.meta.dir, "../.."));
    const model = scriptedProvider([
      call("react", "heart", { emoji: "🫶", done: true }),
      call("react", "two", { emoji: "🔥🔥" }),
      call("read", "own", { path: join(source, "docs", "LINES.md") }),
      call("read", "other", { path: outside }),
      call("react", "back", { emoji: "", done: true }),
      [
        { type: "text", delta: '{"act": false, "reason": "known"}' },
        { type: "done", reason: "end" },
      ],
    ]);
    app = await createAppService(home, null, undefined, model);
    const runtime = app.lines;
    if (!runtime) throw new Error("Missing Lines workspace");
    const line = runtime.first;
    const { book } = line;
    const events: Event[] = [];
    app.session.subscribe((event) => events.push(event));
    const handlers = linesHandlers(app);
    const observe = (...actions: object[]) =>
      handlers["lines.actions"]({
        type: "lines.actions",
        device: "desktop",
        now: Date.now(),
        actions: actions.map((action) => ({ at: Date.now(), screen: "Chat", ...action })),
      });
    const send = (prompt: string) =>
      line.voice.person({ type: "run", prompt }, { device: "desktop", input: "text" });
    const lastRequest = () => JSON.stringify(model.requests.at(-1)?.messages);

    await observe(
      { kind: "open", name: "the screen Chat" },
      { kind: "press", name: "Apply", role: "button", region: "Sandbox", disabled: true },
    );
    await send("oh, missed that");
    const first = book.journal.findLast((e) => e.origin);
    expect(first?.actions).toContain("## What they did in Flecten just before");
    expect(first?.actions).toContain('Chat > Sandbox: pressed the disabled button "Apply"');
    expect(lastRequest()).toContain("pressed the disabled button");
    expect(runtime.state().lines[0]?.reactions).toEqual({ [first?.id ?? ""]: "🫶" });
    expect(book.channels.unread).toBe(0);
    expect(model.requests).toHaveLength(1);

    // The earlier press is not repeated, two emoji are refused, the source opens and nothing else.
    await send("why is it grey?");
    expect(book.journal.findLast((e) => e.origin)?.actions).toBeUndefined();
    const result = (id: string) => {
      const event = events.findLast((e) => e.type === "tool.finished" && e.call.id === id);
      return event?.type === "tool.finished" ? event.result : undefined;
    };
    expect(result("two")?.ok).toBe(false);
    expect(result("own")?.ok).toBe(true);
    expect(result("other")?.ok).toBe(false);
    expect(Object.values(runtime.state().lines[0]?.reactions ?? {})).toEqual(["🫶"]);

    // Taken back from the newest message, which had none; the first one keeps its own.
    const failure = { kind: "error", name: "Provider request failed", sessionId: "chat-1" };
    await observe(failure);
    await waitFor(() => book.journal.at(-1)?.decision === "skipped");
    expect(book.journal.at(-1)).toMatchObject({ kind: "incident", reason: "known" });
    expect(lastRequest()).toContain("Error shown to the person: Provider request failed");
    const asked = model.requests.length;
    await observe(failure);
    await observe({ ...failure, name: "Another one", sessionId: book.sessionId });
    expect(model.requests).toHaveLength(asked);

    await runtime.change({ awareness: false });
    await observe({ kind: "press", name: "Send", role: "button" });
    expect(runtime.awareness.block("desktop", 0)).toBeUndefined();
  } finally {
    await app?.dispose();
    for (const [key, value] of before)
      if (value === undefined) delete process.env[key];
      else process.env[key] = value;
    await rm(profile, { recursive: true, force: true });
  }
}, 30_000);
