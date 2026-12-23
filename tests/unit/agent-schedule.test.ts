import { afterAll, afterEach, beforeAll, describe, expect, test } from "bun:test";
import { mkdir, mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import type { AgentHost } from "../../src/app/agent/host";
import { monitorTools } from "../../src/app/agent/monitor";
import { describeCron, nextCron, parseCron } from "../../src/app/schedule/cron";
import { Monitor } from "../../src/app/schedule/monitor";
import { ScheduleService } from "../../src/app/schedule/service";
import type { Event, RoutedCommand } from "../../src/core/types";
import { sessionPaths } from "../../src/store/paths";
import { TerminalManager } from "../../src/terminal/manager";
import type { ToolContext } from "../../src/tools/types";

const zone = process.env.TZ;
beforeAll(() => {
  process.env.TZ = "Europe/Kyiv";
});
afterAll(() => {
  if (zone === undefined) delete process.env.TZ;
  else process.env.TZ = zone;
});

const at = (text: string) => new Date(text).getTime();
const next = (cron: string, after: string) => nextCron(parseCron(cron), at(after));
const MINUTE = 60_000;
const DAY = 1440 * MINUTE;

describe("cron", () => {
  test("lists, ranges, steps and weekdays", () => {
    expect(next("0 9 * * 1-5", "2027-01-08T09:00:00")).toBe(at("2027-01-11T09:00:00"));
    expect(next("*/15 8,20 * * *", "2027-01-08T08:45:00")).toBe(at("2027-01-08T20:00:00"));
    expect(next("0 0 * * 7", "2027-01-08T12:00:00")).toBe(at("2027-01-10T00:00:00"));
    // Both day fields restricted: either one is enough.
    expect(next("0 0 15 * 1", "2027-01-08T00:00:00")).toBe(at("2027-01-11T00:00:00"));
    expect(() => parseCron("61 * * * *")).toThrow("minute");
    expect(() => parseCron("* * *")).toThrow("five fields");
    expect(() => parseCron("*/0 * * * *")).toThrow("minute");
  });

  test("month ends and leap days", () => {
    expect(next("0 9 31 * *", "2027-01-31T09:00:00")).toBe(at("2027-03-31T09:00:00"));
    expect(next("0 0 29 2 *", "2027-01-01T00:00:00")).toBe(at("2028-02-29T00:00:00"));
    expect(next("0 0 31 2 *", "2027-01-01T00:00:00")).toBeUndefined();
  });

  test("daylight saving", () => {
    // 03:00 to 04:00 does not exist in Kyiv on 28 March 2027.
    const skipped = next("30 3 * * *", "2027-03-28T00:00:00") as number;
    expect(new Date(skipped).getHours()).toBe(4);
    expect(next("30 3 * * *", new Date(skipped).toISOString())).toBe(at("2027-03-29T03:30:00"));
    // 03:00 to 04:00 happens twice on 31 October 2027.
    const repeated = next("30 3 * * *", "2027-10-31T00:00:00") as number;
    expect(next("30 3 * * *", new Date(repeated).toISOString())).toBe(at("2027-11-01T03:30:00"));
  });

  test("describes what it can put into words", () => {
    expect(describeCron("0 9 * * 1-5")).toEqual({
      kind: "days",
      time: "09:00",
      days: [1, 2, 3, 4, 5],
    });
    expect(describeCron("*/15 * * * *")).toEqual({ kind: "minutes", every: 15 });
    expect(describeCron("*/7 * * * *").kind).toBe("cron");
  });
});

let cwd = "";
let services: ScheduleService[] = [];
afterEach(async () => {
  for (const service of services) await service.dispose();
  services = [];
  if (cwd) await rm(cwd, { recursive: true, force: true });
  cwd = "";
});

async function chat(id: string) {
  const path = sessionPaths(cwd, id).events;
  await mkdir(dirname(path), { recursive: true });
  await writeFile(path, "");
}

async function setup() {
  cwd = await mkdtemp(join(tmpdir(), "flecten-schedule-"));
  await chat("s_one");
  const clock = { now: at("2027-01-08T12:00:00") };
  const sent: Extract<RoutedCommand, { type: "run" }>[] = [];
  const listeners = new Set<(event: Event) => void>();
  const busy = new Set<string>();
  const result = { stopReason: "done", summary: "" };
  const emit = (event: unknown) => {
    for (const listener of [...listeners]) listener(event as Event);
  };
  const open = () => {
    const service = new ScheduleService({
      cwd,
      pool: {
        send: async (command) => {
          const run = command as Extract<RoutedCommand, { type: "run" }>;
          sent.push(run);
          await chat(run.sessionId as string);
          emit({ type: "session.started", sessionId: run.sessionId, internal: true });
          return { ...result };
        },
        subscribe: (listener) => {
          listeners.add(listener);
          return () => listeners.delete(listener);
        },
        running: (id) => busy.has(id),
        flush: async () => undefined,
      },
      trusted: () => true,
      checkModel: () => undefined,
      choose: async () => undefined,
      rename: async () => undefined,
      error: (error) => {
        throw error;
      },
      now: () => clock.now,
    });
    services.push(service);
    return service;
  };
  const step = async (service: ScheduleService, ms = 0) => {
    clock.now += ms;
    await service.tick();
    await service.idle();
  };
  const wake = (service: ScheduleService, title: string, minutes: number) =>
    service.save({
      sessionId: "s_one",
      wake: true,
      title,
      prompt: `Do ${title}.`,
      at: new Date(clock.now + minutes * MINUTE).toISOString(),
    });
  return { clock, sent, busy, result, emit, open, step, wake, service: open() };
}

describe("schedule service", () => {
  test("a new wake-up replaces the waiting one, runs internally and removes itself", async () => {
    const { service, sent, step, wake } = await setup();
    await wake(service, "first", 5);
    await wake(service, "second", 10);
    expect((await service.list()).map((entry) => entry.title)).toEqual(["second"]);
    expect(await service.holds()).toBe(true);
    await step(service, 10 * MINUTE);
    expect(sent).toHaveLength(1);
    expect(sent[0]).toMatchObject({ sessionId: "s_one", internal: true });
    expect(sent[0]?.prompt).toContain("Do second.");
    expect(sent[0]?.prompt).not.toContain("Late by");
    expect(await service.list()).toEqual([]);
    expect(await service.holds()).toBe(false);
  });

  test("a busy chat gets everything that waited in one run", async () => {
    const { service, sent, busy, step, wake, clock } = await setup();
    await wake(service, "deploy", 5);
    await service.save({
      sessionId: "s_one",
      title: "issues",
      prompt: "Go through new issues.",
      cron: "5 12 * * *",
    });
    busy.add("s_one");
    await step(service, 6 * MINUTE);
    expect(sent).toHaveLength(0);
    busy.delete("s_one");
    await step(service, MINUTE);
    expect(sent).toHaveLength(1);
    expect(sent[0]?.prompt).toContain("Do deploy.");
    expect(sent[0]?.prompt).toContain("Go through new issues.");
    const [entry] = await service.list();
    expect(entry?.lastRun).toMatchObject({ chat: "s_one", outcome: "done" });
    expect(Date.parse(entry?.nextRun as string)).toBeGreaterThan(clock.now);
  });

  test("entries survive a restart, run late once, and not after seven days", async () => {
    const { service, open, sent, step, clock } = await setup();
    await service.save({
      sessionId: "s_one",
      newChat: true,
      title: "daily",
      prompt: "Daily.",
      cron: "0 9 * * *",
    });
    await service.dispose();
    clock.now += 3 * DAY;
    const second = open();
    await step(second);
    await step(second);
    expect(sent).toHaveLength(1);
    expect(sent[0]?.prompt).toContain("Late by: 2 days");
    expect(sent[0]?.sessionId).not.toBe("s_one");
    await second.dispose();
    clock.now += 30 * DAY;
    const third = open();
    await step(third);
    expect(sent).toHaveLength(1);
    const [entry] = await third.list();
    expect(Date.parse(entry?.nextRun as string)).toBeGreaterThan(clock.now);
    const stored = await readFile(join(cwd, ".flecten", "schedules.json"), "utf8");
    expect(JSON.parse(stored).schedules).toHaveLength(1);
  });

  test("three failures pause an entry and say why; resuming clears it", async () => {
    const { service, result, step } = await setup();
    result.stopReason = "error";
    result.summary = "no credit";
    const { id } = await service.save({
      sessionId: "s_one",
      title: "often",
      prompt: "Look.",
      cron: "* * * * *",
    });
    for (let run = 0; run < 4; run++) await step(service, MINUTE);
    const [entry] = await service.list();
    expect(entry).toMatchObject({
      enabled: false,
      failures: 3,
      paused: { reason: "failures", detail: "no credit" },
    });
    expect(await service.save({ id, enabled: true })).toMatchObject({ enabled: true, failures: 0 });
  });

  test("deleting a chat removes what targets it", async () => {
    const { service, wake } = await setup();
    await wake(service, "mine", 5);
    await service.save({
      sessionId: "s_one",
      newChat: true,
      title: "own chats",
      prompt: "x",
      cron: "0 9 * * *",
    });
    await service.forget("s_one");
    expect((await service.list()).map((entry) => entry.title)).toEqual(["own chats"]);
  });

  test("stopping a woken run cancels the wake-up it set", async () => {
    const { service, result, step, wake, emit } = await setup();
    await service.save({
      sessionId: "s_one",
      title: "check",
      prompt: "x",
      at: new Date(at("2027-01-08T12:01:00")).toISOString(),
    });
    result.stopReason = "stopped";
    let set: Promise<unknown> | undefined;
    const off = service.subscribe(() => {
      set ??= wake(service, "again", 5);
    });
    await step(service, MINUTE);
    off();
    await set;
    emit({ type: "status" });
    expect((await service.list()).filter((entry) => entry.wake)).toEqual([]);
  });

  test("a background command wakes only an idle chat", async () => {
    const { service, sent, busy, step, emit } = await setup();
    const job = {
      id: "job-1",
      command: "bun test",
      status: "exited",
      startedAt: 1,
      exitCode: 0,
      signal: null,
      timedOut: false,
      durationMs: 1000,
    };
    const done = { type: "job.finished", sessionId: "s_one", job, notify: true };
    busy.add("s_one");
    emit(done);
    busy.clear();
    await step(service);
    expect(sent).toHaveLength(0);
    emit(done);
    await step(service);
    expect(sent[0]?.prompt).toContain("Background command finished");
  });
});

describe("monitor", () => {
  test("joins close lines and stops a flood", () => {
    let now = 0;
    const monitor = new Monitor("log", 30, () => now);
    monitor.output("one\ntw");
    now = 500;
    monitor.output("o\nthree");
    expect(monitor.take(now)).toBeUndefined();
    now = 2_000;
    expect(monitor.take(now)?.lines).toEqual(["one", "two"]);
    monitor.output("\n".padStart(2, "x").repeat(200));
    const last = monitor.take(now);
    expect(last?.ended).toContain("more than 100 lines");
    expect(monitor.closed).toBe(true);
  });

  test("the tool runs a command and brings its lines and exit to the chat", async () => {
    const { service, sent, step, clock } = await setup();
    const terminals = new TerminalManager();
    const [tool] = monitorTools({ monitors: service } as unknown as AgentHost);
    const context = {
      sessionId: "s_one_worker",
      approvalSessionId: "s_one",
      cwd,
      terminals,
      logDir: cwd,
      signal: new AbortController().signal,
    } as unknown as ToolContext;
    const result = await tool?.execute(
      { command: "printf 'red\\n'; echo noise >&2; printf 'green\\n'", description: "build" },
      context,
    );
    expect(result?.output).toContain("job-1");
    await terminals.settledJob("job-1");
    clock.now += 1;
    await step(service);
    expect(sent[0]?.sessionId).toBe("s_one");
    expect(sent[0]?.prompt).toContain("red\ngreen");
    expect(sent[0]?.prompt).not.toContain("noise");
    expect(sent[0]?.prompt).toContain("exit code 0");
    await terminals.closeAll();
  });
});
