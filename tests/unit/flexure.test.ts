import { describe, expect, test } from "bun:test";
import type { PickerGroup } from "../../ui/src/lib/models/picker-list";
import { visitPlace } from "../../ui/src/lib/themes/flexure/places";
import { SCALE_FROM, scaleStops, stopAt } from "../../ui/src/lib/themes/flexure/scale";
import { RECENT_LIMIT, type Seat, seatChats } from "../../ui/src/lib/themes/flexure/seats";
import { stringOffset } from "../../ui/src/lib/themes/flexure/string-paint";
import { tileHue } from "../../ui/src/lib/themes/flexure/tile";
import type { Project, Task } from "../../ui/src/lib/types";

const chat = (id: string, status: Task["status"], minute: number): Task =>
  ({
    id,
    title: id,
    status,
    updatedAt: `2026-12-25T10:${String(minute).padStart(2, "0")}:00Z`,
  }) as Task;
const project = (...tasks: Task[]): Project =>
  ({ id: "p", name: "p", tasks }) as unknown as Project;
const ids = (rows: { family: { task: Task } }[]): string[] => rows.map((row) => row.family.task.id);

describe("flexure sidebar", () => {
  test("chats that wait come first, working ones stand apart, the rest go by time", () => {
    const plan = seatChats(
      [
        project(
          chat("old", "done", 1),
          chat("busy", "working", 2),
          chat("asks", "waiting", 0),
          chat("new", "done", 5),
        ),
      ],
      new Map(),
      "",
      false,
    );
    expect(ids(plan.list)).toEqual(["asks", "new", "old"]);
    expect(ids(plan.work)).toEqual(["busy"]);
  });

  test("a chat finished unseen is fresh until it is opened, and an update does not move it", () => {
    const seats = new Map<string, Seat>();
    seatChats([project(chat("a", "working", 1), chat("b", "done", 3))], seats, "", false);
    const done = seatChats([project(chat("a", "done", 2), chat("b", "done", 3))], seats, "", false);
    expect(done.list.map((row) => row.sign)).toEqual(["rest", "fresh"]);
    const opened = seatChats(
      [project(chat("a", "done", 9), chat("b", "done", 3))],
      seats,
      "p/a",
      false,
    );
    expect(ids(opened.list)).toEqual(["b", "a"]);
    expect(opened.list.map((row) => row.sign)).toEqual(["rest", "rest"]);
  });

  test("older chats fold away, a search shows them all", () => {
    const many = project(
      ...Array.from({ length: RECENT_LIMIT + 3 }, (_, i) => chat(`c${i}`, "done", i)),
    );
    expect(seatChats([many], new Map(), "", false).old).toHaveLength(3);
    expect(seatChats([many], new Map(), "", true).old).toHaveLength(0);
  });

  test("the last three places stay at hand and keep their order", () => {
    expect(visitPlace(["atlas", "kanban", "review"], "twin")).toEqual(["twin", "atlas", "kanban"]);
    expect(visitPlace(["atlas", "kanban"], "kanban")).toEqual(["atlas", "kanban"]);
    expect(visitPlace(["atlas"], "agent")).toEqual(["atlas"]);
  });

  test("a project keeps its hue", () => {
    expect(tileHue("flecten")).toBe(tileHue("flecten"));
    expect(tileHue("flecten")).not.toBe(tileHue("flectem"));
  });
});

test("the string is straight at rest, swells for a waiting chat and stays joined to the pocket", () => {
  const rest = {
    height: 900,
    edge: 288,
    top: 300,
    bottom: 350,
    dip: 1,
    ripple: 0,
    reach: 330,
    seconds: 0,
    ceiling: 90,
    live: [],
    pull: { y: 0, by: 0 },
  };
  expect(stringOffset(rest, 600)).toBe(288);
  const need = { ...rest, live: [{ y: 600, need: 1, wave: 0, glow: 0, tight: 1 }] };
  expect(stringOffset(need, 600)).toBeCloseTo(288 + 25, 1);
  expect(stringOffset(need, 700)).toBeCloseTo(288, 1);
  const working = { ...rest, live: [{ y: 380, need: 0, wave: 1, glow: 0, tight: 1 }] };
  expect(stringOffset(working, 374)).toBe(288);
});

describe("flexure model scale", () => {
  const groups = [
    {
      provider: {
        id: "x",
        models: {
          a: { reasoningLevels: ["low", "high"] },
          b: { reasoningLevels: ["high"] },
          c: { reasoningMode: "toggle" },
        },
      },
      entries: [{ id: "a" }, { id: "b" }, { id: "c" }],
      expanded: true,
    },
  ] as unknown as PickerGroup[];
  const stops = scaleStops(groups);

  test("equal levels stand under each other", () => {
    expect(stops.get("x/a")?.map((stop) => stop.level)).toEqual(["auto", "low", "high"]);
    expect(stops.get("x/b")?.at(-1)).toEqual(stops.get("x/a")?.at(-1));
    expect(stops.get("x/c")).toEqual([
      { level: "none", at: SCALE_FROM },
      { level: "auto", at: 1 },
    ]);
  });

  test("the pointer picks the stop its fill reaches, the name picks none", () => {
    const own = stops.get("x/a") ?? [];
    expect(stopAt(own, 0.2)).toBeUndefined();
    expect(stopAt(own, SCALE_FROM)?.level).toBe("auto");
    expect(stopAt(own, 0.7)?.level).toBe("low");
    expect(stopAt(own, 1.2)?.level).toBe("high");
  });
});
