import { afterEach, beforeEach, expect, test } from "bun:test";
import type {
  Computer,
  ComputerActivity,
  ComputerLoad,
  ComputerProjects,
} from "../../shared/computers";
import type { Move } from "../../shared/moves";
import type { Candidate } from "../../ui/src/lib/computers/choice";
import type { ChatMark } from "../../ui/src/lib/computers/moves.svelte";
import type { AgentInfo, AgentSessionSummary, Project } from "../../ui/src/lib/types";
import "../helpers/svelte-runes";

const { Projects } = await import("../../ui/src/lib/run/projects.svelte");
const { computers } = await import("../../ui/src/lib/computers/store.svelte");
const { chooseComputer } = await import("../../ui/src/lib/computers/choice");
const { moveState } = await import("../../ui/src/lib/computers/moves.svelte");
const { computerStatus, placeMark } = await import("../../ui/src/lib/computers/status");
const { chosenComputer, projectsOfComputer } = await import("../../ui/src/lib/sidebar-projects");
const { setLocale } = await import("../../ui/src/lib/i18n.svelte");
const { toast } = await import("../../ui/src/lib/toast.svelte");

const STUDIO = "pc_0123456789abcdef";
const PATH = "/home/me/app";
const studio = { id: STUDIO, name: "studio", status: "online", lastSeenAt: null } as Computer;
const session: AgentSessionSummary = {
  id: "same-id",
  title: "Task",
  updatedAt: new Date().toISOString(),
  stopReason: "done",
};
const folder = { name: "app", path: PATH, projectRoot: PATH, trust: "trusted" as const };
const doing = (patch: Partial<ComputerActivity>): ComputerActivity => ({
  cwd: PATH,
  sessionId: session.id,
  running: false,
  approvals: 0,
  questions: 0,
  ...patch,
});

function remote(activity: ComputerActivity[]): void {
  computers.list = [studio];
  computers.known = {
    [STUDIO]: {
      id: STUDIO,
      revision: 1,
      projects: [{ ...folder, sessions: [session] }],
      activity,
    } as unknown as ComputerProjects,
  };
}

beforeEach(() => setLocale("en"));
afterEach(() => {
  computers.list = [];
  computers.known = {};
  toast.dispose();
  toast.items = [];
});

test("the same path on two computers stays two projects, each with its own waits", () => {
  remote([doing({ running: true })]);
  const projects = new Projects();
  projects.entries = [{ ...folder, sessions: [session] }];
  const elsewhere = { cwd: "/elsewhere" } as AgentInfo;
  const groups = () => projects.groups(elsewhere, [], () => "done");
  const statuses = () => groups().map((group) => group.tasks?.[0]?.status);

  expect(groups().map((group) => [group.id, group.location])).toEqual([
    [PATH, undefined],
    [`${STUDIO}:${PATH}`, STUDIO],
  ]);
  expect(statuses()).toEqual(["done", "working"]);

  projects.waiting([{ cwd: PATH, sessionId: session.id, approvals: 1, questions: 0 }], "");
  expect(statuses()).toEqual(["waiting", "working"]);

  // A wait that names the other computer is announced by the computers store, not twice.
  toast.items = [];
  projects.waiting(
    [{ cwd: PATH, location: STUDIO, sessionId: session.id, approvals: 1, questions: 0 }],
    "",
  );
  expect(toast.items).toHaveLength(0);
  expect(statuses()).toEqual(["done", "working"]);

  remote([doing({ questions: 1 })]);
  expect(statuses()).toEqual(["done", "waiting"]);
});

test("the folder in front is matched by computer as well as by path", () => {
  remote([]);
  const projects = new Projects();
  projects.entries = [{ ...folder, sessions: [] }];
  const info = { cwd: PATH, location: STUDIO } as AgentInfo;
  expect(projects.groups(info, [], () => "done").map((group) => group.current)).toEqual([
    false,
    true,
  ]);
});

test("the computer filter falls back to everything when its computer is gone", () => {
  const list = [
    { id: PATH, name: "app", tasks: [] },
    { id: `${STUDIO}:${PATH}`, name: "app", location: STUDIO, tasks: [] },
  ] as unknown as Project[];
  const shown = (saved: string, ids: string[]) =>
    projectsOfComputer(list, chosenComputer(saved, ids)).map((project) => project.id);

  expect(shown("", [STUDIO])).toHaveLength(2);
  expect(shown("local", [STUDIO])).toEqual([PATH]);
  expect(shown(STUDIO, [STUDIO])).toEqual([`${STUDIO}:${PATH}`]);
  expect(shown(STUDIO, ["pc_ffffffffffffffff"])).toHaveLength(2);
  expect(shown("local", [])).toHaveLength(2);
});

test("a computer's status is told in words", () => {
  const now = new Date("2026-03-01T12:00:00Z");
  const say = (status: Computer["status"], activity: ComputerActivity[] = []) =>
    computerStatus({ status, lastSeenAt: "2026-03-01T10:00:00Z" }, activity, now);
  const working = doing({ running: true });
  const waiting = doing({ approvals: 1 });

  expect(say("online")).toBe("Online");
  expect(say("online", [working, working])).toBe("Online, 2 working");
  expect(say("online", [working, waiting])).toBe("1 needs your decision");
  expect(say("online", [waiting, waiting])).toBe("2 need your decision");
  expect(say("offline")).toBe("Offline, seen 2 hr. ago");
  expect(say("connecting")).toBe("Connecting");
  expect(say("refused")).toBe("Removed this computer");
  expect(say("outdated")).toBe("Needs a Flecten update");
  expect(placeMark({ ...studio, status: "offline" }, [], false, now)).toEqual({
    tag: undefined,
    tooltip: "studio is offline",
    away: true,
  });
});

test("a new chat can move to the same repository on this computer and back", async () => {
  const { chatSpots } = await import("../../ui/src/lib/computers/places");
  computers.list = [studio];
  const repository = "github.com/acme/shop";
  computers.known = {
    [studio.id]: {
      ...(computers.known[studio.id] as ComputerProjects),
      projects: [
        {
          path: "/srv/shop",
          projectRoot: "/srv/shop",
          name: "shop",
          trust: "trusted",
          repository,
          sessions: [],
        },
      ],
    },
  };
  computers.local = () => [
    { path: "/work/shop", name: "shop", repository, projectRoot: "/work/shop", sessions: [] },
  ];
  const labels = (from: { path: string; name: string; location?: string }) =>
    chatSpots(from, repository).map((spot) => [spot.path, spot.location, spot.current]);
  expect(labels({ path: "/work/shop", name: "shop" })).toEqual([
    ["/work/shop", undefined, true],
    ["/srv/shop", studio.id, false],
  ]);
  expect(labels({ path: "/srv/shop", name: "shop", location: studio.id })).toEqual([
    ["/work/shop", undefined, false],
    ["/srv/shop", studio.id, true],
  ]);
  expect(chatSpots({ path: "/work/shop", name: "shop" }, null)).toEqual([]);
});

test("the automatic choice keeps the current computer unless another is clearly better", () => {
  const load = (patch: Partial<ComputerLoad> = {}) => ({
    cores: 8,
    cpu: 0,
    memory: 1,
    running: 0,
    ...patch,
  });
  const at = (location: string | undefined, patch: Partial<Candidate> = {}): Candidate => ({
    location,
    online: true,
    folder: true,
    model: true,
    load: load(),
    weight: 1,
    ...patch,
  });
  const here = at(undefined);
  const pick = (current: Candidate, ...others: Candidate[]) =>
    chooseComputer([current, ...others], current).location;

  expect(pick(here, at("a", { load: load({ cores: 9 }) }))).toBeUndefined();
  expect(pick(here, at("a", { load: load({ cores: 16 }) }), at("b"))).toBe("a");
  for (const unfit of [
    { online: false },
    { folder: false },
    { model: false },
    { load: null },
    { load: load({ cores: 64, cpu: 0.96 }) },
    { load: load({ cores: 64, memory: 0.04 }) },
    { weight: 0 as const },
  ])
    expect(pick(here, at("a", unfit))).toBeUndefined();
  // Weights and agents already at work count.
  expect(pick(here, at("a", { weight: 2 }))).toBe("a");
  expect(pick(here, at("a", { load: load({ cores: 16, running: 1 }) }))).toBeUndefined();
  // A current computer that may not be chosen gives the chat away; one that told nothing keeps it.
  expect(pick(at(undefined, { weight: 0 }), at("a", { load: load({ cores: 1 }) }))).toBe("a");
  expect(pick(at(undefined, { load: null }), at("a"))).toBeUndefined();
});

test("a moving chat says where it is on both sides", () => {
  const source = { cwd: PATH };
  const target = { location: STUDIO, cwd: "/srv/app" };
  const move = (patch: Partial<Move> = {}): Move => ({
    id: "mv_0123456789abcdef",
    sessionId: session.id,
    title: "Task",
    from: { location: null, name: "desk", cwd: PATH },
    to: { location: STUDIO, name: "studio", cwd: "/srv/app" },
    state: "moving",
    phase: "sending",
    bytes: 1,
    total: 2,
    error: null,
    detail: null,
    startedAt: "2026-03-01T10:00:00.000Z",
    landed: null,
    ...patch,
  });
  const line = (moves: Move[], at: typeof source, mark?: ChatMark, offline?: string) =>
    moveState(moves, session.id, at, mark, () => offline);
  const kind = (patch: Partial<Move>, offline?: string) =>
    line([move(patch)], source, undefined, offline)?.kind;

  expect(kind({})).toBe("moving");
  expect(kind({}, "studio")).toBe("waiting");
  expect(kind({ state: "unknown" })).toBe("unknown");
  expect(kind({ state: "failed", error: "no_space" })).toBe("failed");
  // Cancelled by the person: nothing to say.
  expect(kind({ state: "failed", error: "closed" })).toBeUndefined();
  expect(line([move({ state: "done" })], source)).toEqual({
    kind: "left",
    name: "studio",
    peer: { location: STUDIO, cwd: "/srv/app" },
  });
  // Arrived for the first time: nothing, even while the list still marks an older departure.
  const gone: ChatMark = {
    state: "left",
    peer: { location: STUDIO, name: "studio", cwd: "/srv/app" },
  };
  expect(line([move({ state: "done" })], target as typeof source, gone)).toBeNull();
  // The newest move wins.
  const back = move({
    id: "mv_fedcba9876543210",
    from: { location: STUDIO, name: "studio", cwd: "/srv/app" },
    to: { location: null, name: "desk", cwd: PATH },
    state: "done",
    startedAt: "2026-03-01T11:00:00.000Z",
  });
  expect(line([back, move({ state: "done" })], source)).toBeNull();
  // Without a move the mark of the chat speaks.
  expect(line([], source, gone)?.kind).toBe("left");
  expect(line([], source, { ...gone, state: "leaving" })?.kind).toBe("moving");
  expect(line([], source, { ...gone, state: "arrived" })).toBeNull();
});

test("a chat that left is listed once", () => {
  remote([]);
  const moved = {
    state: "left" as const,
    peer: { location: STUDIO, name: "studio", cwd: PATH },
  };
  const projects = new Projects();
  projects.entries = [{ ...folder, sessions: [{ ...session, moved }] }];
  const listed = () =>
    projects
      .groups(null, [], () => "done")
      .map((group) => group.tasks?.map((task) => task.moved ?? "here"));

  expect(listed()).toEqual([[], ["here"]]);
  computers.known = {};
  expect(listed()).toEqual([["studio"]]);
});
