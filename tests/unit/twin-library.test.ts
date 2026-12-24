import { expect, test } from "bun:test";
import { mkdtemp, readdir, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import {
  type TwinCandidate,
  TwinCandidateSchema,
  TwinDecisionSchema,
  TwinEntrySchema,
} from "../../shared/twin";
import { acceptExtraction } from "../../src/twin/extraction";
import { TwinLibrary, twinHome } from "../../src/twin/library";
import type { SourceMessage } from "../../src/twin/sources";
import {
  buildTaughtTwinCandidate,
  emptyTwinState,
  mergeTwinAdditions,
  TwinStateStore,
} from "../../src/twin/state";
import { learned } from "../helpers/twin";

const message = (id: string, sessionId: string, text: string): SourceMessage => ({
  id,
  sourceId: "flecten",
  sessionId,
  reference: `${sessionId}.jsonl:1`,
  text,
  digest: `digest-${id}`,
});

const stored = (id: string, sessionId: string, fields: Partial<TwinCandidate> = {}) =>
  TwinCandidateSchema.parse({
    id,
    layer: "case",
    area: { type: "design", subtype: "sites" },
    reaction: "calm",
    summary: `Case ${id}`,
    content: "What happened",
    appliesWhen: "Landing page",
    evidence: [
      { sourceId: "flecten", sessionId, reference: "r", quote: "короче", digest: `d-${id}` },
    ],
    ...fields,
  });

async function folder() {
  const path = await mkdtemp(join(tmpdir(), "twin-library-"));
  return { path, [Symbol.asyncDispose]: () => rm(path, { recursive: true, force: true }) };
}

test("One event stays a case: a pattern needs the same thing in two different sessions", () => {
  const known = [stored("first", "s1"), stored("same-chat", "s2")];
  const propose = (basis: string[]) =>
    acceptExtraction(
      {
        candidates: [
          learned({
            layer: "pattern",
            type: "Design",
            subtype: " Sites ",
            basis,
            evidence: [{ sourceMessageId: "m", quote: "короче" }],
          }),
        ],
      },
      [message("m", "s2", "сделай короче")],
      known,
      [],
      true,
    ).candidates[0];
  expect(propose(["first"])).toMatchObject({
    layer: "pattern",
    basis: ["first"],
    area: { type: "design", subtype: "sites" },
  });
  // The other case came from this very chat, so nothing has repeated yet.
  expect(propose(["same-chat"])).toMatchObject({ layer: "case", basis: [] });
  expect(propose([])).toMatchObject({ layer: "case" });
  expect(propose(["invented"])).toMatchObject({ layer: "case", basis: [] });
});

test("Newer words retire a generalization but never the cases under it or a rule I stated", () => {
  const now = new Date().toISOString();
  const entry = (candidate: TwinCandidate) =>
    TwinEntrySchema.parse({ ...candidate, revision: 1, updatedAt: now });
  const entries = [
    entry(stored("case", "s1")),
    entry(stored("pattern", "s1", { layer: "pattern", basis: ["case"] })),
    entry(stored("rule", "s1", { layer: "rule" })),
  ];
  const accepted = acceptExtraction(
    {
      candidates: [
        learned({
          contradicts: ["case", "pattern", "rule"],
          evidence: [{ sourceMessageId: "m", quote: "тут наоборот длиннее" }],
        }),
      ],
    },
    [message("m", "s9", "тут наоборот длиннее")],
    entries,
    [],
    true,
  );
  const next = mergeTwinAdditions(
    { ...emptyTwinState(), entries },
    { candidates: accepted.candidates, digests: [], retired: ["case", "pattern", "rule"] },
    100,
  );
  expect(accepted.retired).toEqual(["pattern"]);
  expect(next.entries.map((item) => item.id)).toEqual([
    "case",
    "rule",
    accepted.candidates[0]?.id ?? "",
  ]);
});

test("A full library lets old bare summaries go first", () => {
  const entries = ["a", "b"].map((id, index) =>
    TwinEntrySchema.parse({
      ...stored(id, "s1", { layer: index ? "case" : "hint" }),
      revision: 1,
      updatedAt: "2026-01-01T00:00:00.000Z",
    }),
  );
  const next = mergeTwinAdditions(
    { ...emptyTwinState(), entries },
    { candidates: [stored("new", "s2")], digests: [] },
    2,
  );
  expect(next.entries.map((item) => item.id)).toEqual(["b", "new"]);
});

test("Two projects share one library and neither loses what the other learned", async () => {
  await using root = await folder();
  const [one, two] = [join(root.path, "one"), join(root.path, "two")].map(
    (cwd) => new TwinStateStore(cwd),
  );
  if (!one || !two) throw new Error("Missing store");
  let first = await one.load();
  let second = await two.load();
  const add = (state: typeof first, id: string) => {
    const { accepted: _accepted, ...next } = mergeTwinAdditions(
      state,
      { candidates: [stored(id, id)], digests: [id] },
      100,
    );
    return { ...state, ...next };
  };
  first = await one.save(first, add(first, "from-one"));
  second = await two.save(second, { ...add(second, "from-two"), enabled: true });
  expect(second.entries.map((entry) => entry.id)).toEqual(["from-one", "from-two"]);
  first = { ...first, ...(await one.library.changed()) };
  expect(first.entries).toHaveLength(2);
  expect(first.processed).toEqual(["from-one", "from-two"]);
  // The switch belongs to a project, the cases belong to the person.
  expect(first.enabled).toBe(false);
  const forgotten = { ...first, entries: first.entries.filter((e) => e.id !== "from-two") };
  await one.save(first, forgotten);
  expect((await two.library.changed())?.entries.map((entry) => entry.id)).toEqual(["from-one"]);
});

test("The old project file becomes hints in the shared library and keeps a backup", async () => {
  await using root = await folder();
  const path = join(root.path, ".flecten/twin.json");
  const {
    layer: _layer,
    area: _area,
    before: _b,
    after: _a,
    basis: _basis,
    ...old
  } = stored("old", "s1");
  const { entries: _entries, processed: _processed, ...project } = emptyTwinState();
  await Bun.write(
    path,
    JSON.stringify({
      version: 2,
      ...project,
      enabled: true,
      entries: [{ ...old, revision: 1, updatedAt: "2026-01-01T00:00:00.000Z" }],
      processed: ["hash"],
    }),
  );
  const store = new TwinStateStore(root.path);
  const state = await store.load();
  expect(state).toMatchObject({ enabled: true, processed: [] });
  expect(state.entries[0]).toMatchObject({ id: "old", layer: "hint" });
  expect((await Bun.file(path).json()).version).toBe(3);
  expect((await Bun.file(`${path}.v2.bak`).json()).entries).toHaveLength(1);
  expect((await new TwinStateStore(root.path).load()).entries).toHaveLength(1);
});

test("The library is plain folders by type and subtype, and forgotten cases leave the disk", async () => {
  const library = new TwinLibrary(twinHome());
  const entry = (candidate: TwinCandidate) =>
    TwinEntrySchema.parse({ ...candidate, revision: 1, updatedAt: "2026-01-01T00:00:00.000Z" });
  const site = entry(
    stored("site", "s1", { before: "color: #fff", after: "color: #eee", strength: 1 }),
  );
  const rule = entry({
    ...buildTaughtTwinCandidate({
      summary: "Ничего не удаляй",
      content: "Не удаляй без разрешения.",
      appliesWhen: "Всегда",
    }),
  });
  await library.update(() => ({ entries: [site, rule], processed: [] }));
  const read = (name: string) => Bun.file(join(library.folder, name)).text();
  expect(await read("index.md")).toContain("- design (1): sites (1)");
  expect(await read("common.md")).toContain("Ничего не удаляй");
  const story = await read("design/sites/cases/site.md");
  for (const part of ["color: #fff", "короче", "color: #eee", "calm"])
    expect(story).toContain(part);
  await library.update((current) => ({ ...current, entries: [rule] }));
  const files = await readdir(library.folder, { recursive: true });
  expect(files.some((name) => name.endsWith("site.md"))).toBe(false);
});

test("One chat uses at most three types and four subtypes", () => {
  const decide = (areas: unknown) =>
    TwinDecisionSchema.safeParse({
      verdict: "pass",
      voice: "",
      instructions: "",
      entryIds: [],
      emotion: "calm",
      areas,
      usage: { input: 0, output: 0, cached: 0 },
      provider: "p",
      model: "m",
    }).success;
  const sub = (type: string, subtype: string) => ({ type, subtype });
  expect(decide([sub("a", "1"), sub("a", "2"), sub("b", "3"), sub("c", "4")])).toBe(true);
  expect(decide([{ type: "a" }, { type: "b" }, { type: "c" }, { type: "d" }])).toBe(false);
  expect(decide(["1", "2", "3", "4", "5"].map((name) => sub("a", name)))).toBe(false);
});
