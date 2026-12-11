import { afterEach, beforeEach, describe, expect, test } from "bun:test";
import {
  BUILTIN_LENSES,
  REVIEW_MODES,
  REVIEW_PRESETS,
  REVIEW_SEVERITIES,
  type ReviewReply,
} from "../../shared/review";
import {
  REVIEW_NOTE_CODES,
  REVIEW_SKIP_REASONS,
  type ReviewFinding,
  type ReviewOverview,
  type ReviewRun,
  type ReviewSuggestions,
} from "../../shared/review-run";
import { t } from "../../ui/src/lib/i18n.svelte";
import {
  lensHint,
  lensLabel,
  lensName,
  modeHint,
  modeLabel,
  noteLabel,
  presetIssueLabel,
  presetLabel,
  severityLabel,
  skipLabel,
  startIssueLabel,
  stationLabel,
  targetLabel,
  timeLabel,
} from "../../ui/src/lib/review/labels";
import { CUSTOM_LENSES_KEY } from "../../ui/src/lib/review/lenses";
import {
  areaPaths,
  changeStations,
  parseRange,
  railSpan,
  SUGGESTIONS_TTL_MS,
  suggestionsStale,
} from "../../ui/src/lib/review/setup";
import { type ReviewHost, ReviewStore } from "../../ui/src/lib/review/store.svelte";

type Command = Record<string, unknown>;

function memoryStorage(): Storage {
  const map = new Map<string, string>();
  return {
    get length() {
      return map.size;
    },
    clear() {
      map.clear();
    },
    getItem(key: string) {
      return map.get(key) ?? null;
    },
    key(index: number) {
      return [...map.keys()][index] ?? null;
    },
    removeItem(key: string) {
      map.delete(key);
    },
    setItem(key: string, value: string) {
      map.set(key, String(value));
    },
  };
}

/** A host that records every command and answers with what `reply` returns. */
function createHost(reply: (command: Command) => ReviewReply) {
  const commands: Command[] = [];
  const chats: string[] = [];
  const opened: string[] = [];
  const host: ReviewHost = {
    request: async (command) => {
      commands.push(command);
      return reply(command);
    },
    openFile: (path, line) => {
      opened.push(`${path}:${line ?? 0}`);
    },
    startFixChat: async (prompt) => {
      chats.push(prompt);
    },
    language: () => "ru",
  };
  const sent = (type: string) => commands.filter((command) => command.type === type);
  return { host, chats, opened, sent };
}

function overview(overrides: Partial<ReviewOverview> = {}): ReviewOverview {
  const none = { files: 0, additions: 0, deletions: 0 };
  return {
    git: true,
    branch: "main",
    presets: [
      { kind: "uncommitted", issue: "empty", ...none },
      { kind: "last-commit", files: 14, additions: 120, deletions: 8, commits: 1 },
      { kind: "unpushed", issue: "no-upstream", ...none },
      { kind: "branch", issue: "on-default-branch", ...none },
      { kind: "since-release", issue: "no-release-tag", ...none },
    ],
    sessions: [{ id: "s1", title: "Login", updatedAt: "2026-01-01T00:00:00.000Z", files: 3 }],
    projectFiles: 40,
    rules: false,
    ...overrides,
  };
}

function run(overrides: Partial<ReviewRun> = {}): ReviewRun {
  return {
    id: "rv_one",
    createdAt: "2026-01-01T00:00:00.000Z",
    status: "running",
    stage: "review",
    target: { kind: "last-commit" },
    lenses: [{ kind: "builtin", id: "correctness" }],
    mode: "single",
    models: [],
    round: 1,
    jobs: [],
    findings: [],
    coverage: {
      total: 1,
      reviewed: 0,
      unreviewed: [],
      unreviewedCount: 0,
      skipped: [],
      skippedCount: 0,
    },
    notes: [],
    incomplete: false,
    usage: { input: 0, output: 0 },
    ...overrides,
  };
}

const FINDING: ReviewFinding = {
  id: "f1",
  title: "Division by zero",
  severity: "high",
  confidence: 100,
  file: "src/pay.ts",
  startLine: 2,
  endLine: 2,
  evidence: "return amount / 0;",
  body: "Divides by zero on every call.",
  preExisting: false,
  lens: "correctness",
  sources: [{ reviewer: "r1", model: "openai/gpt-5" }],
  anchored: true,
  inChange: true,
  verification: "unverified",
  triage: "open",
};

const NO_SUGGESTIONS = { areas: [], lenses: [], sessions: [] };

async function until(check: () => boolean): Promise<void> {
  for (let attempt = 0; attempt < 400; attempt += 1) {
    if (check()) return;
    await new Promise((resolve) => setTimeout(resolve, 5));
  }
  throw new Error("The store did not settle in time.");
}

describe("review store", () => {
  const originalStorage = globalThis.localStorage;

  beforeEach(() => {
    Object.defineProperty(globalThis, "localStorage", {
      value: memoryStorage(),
      configurable: true,
      writable: true,
    });
  });

  afterEach(() => {
    Object.defineProperty(globalThis, "localStorage", {
      value: originalStorage,
      configurable: true,
      writable: true,
    });
  });

  test("picks the newest change that can start and counts the agents of each mode", async () => {
    const { host } = createHost((command) =>
      command.type === "review.list" ? { runs: [] } : { overview: overview() },
    );
    const store = new ReviewStore(host);
    expect(store.startIssue).toBe("preset");
    await store.refresh();
    expect(store.form.tab).toBe("changes");
    expect(store.form.choice).toBe("last-commit");
    expect(store.startIssue).toBeNull();
    expect(store.form.files(store.overview)).toBe(14);
    expect(store.plan.total).toBe(1);

    store.form.mode = "swarm";
    store.form.addModel("openai", "gpt-5");
    store.form.addModel("anthropic", "claude");
    store.form.addModel("openai", "gpt-5");
    expect(store.form.models).toHaveLength(2);
    expect(store.plan).toMatchObject({ shards: 2, reviewers: 10, total: 13 });
    store.form.setModel(0, "anthropic", "claude");
    store.form.removeModel(1);
    expect(store.form.models).toEqual([{ provider: "openai", model: "gpt-5" }]);

    store.form.toggleLens("security");
    store.form.toggleLens("correctness");
    expect(store.form.lenses).toEqual([{ kind: "builtin", id: "correctness" }]);

    store.form.choose("project");
    await store.refresh();
    expect(store.form.choice).toBe("project");
    expect(store.form.tab).toBe("picks");
    expect(store.form.files(store.overview)).toBe(40);
    store.dispose();
  });

  test("sends ranges, described scopes, areas and sessions the way the engine reads them", async () => {
    const { host, sent } = createHost((command) => {
      if (command.type === "review.start") return { run: run({ status: "done", stage: "done" }) };
      return command.type === "review.list" ? { runs: [] } : { overview: overview() };
    });
    const store = new ReviewStore(host);
    const form = store.form;
    await store.refresh();

    form.typeRange("  ");
    expect(store.startIssue).toBe("range");
    await store.start();
    expect(sent("review.start")).toHaveLength(0);

    form.typeRange("main\tfeature ");
    await store.start();
    expect(sent("review.start")[0]).toMatchObject({
      target: { kind: "range", from: "main", to: "feature" },
      lenses: [
        { kind: "builtin", id: "correctness" },
        { kind: "builtin", id: "security" },
      ],
      mode: "single",
      language: "ru",
    });
    expect(sent("review.start")[0]?.note).toBeUndefined();
    expect(sent("review.start")[0]?.models).toBeUndefined();

    form.typeBrief("   ");
    expect(form.tab).toBe("brief");
    expect(store.startIssue).toBe("brief");
    form.typeBrief("  The sign-in form  ");
    await store.start();
    expect(sent("review.start")[1]?.target).toEqual({ kind: "brief", text: "The sign-in form" });

    form.chooseArea("Authentication", [" src/auth ", "src/pages/login.tsx", "src/auth"], 4);
    expect(form.tab).toBe("picks");
    expect(form.files(store.overview)).toBe(4);
    await store.start();
    expect(sent("review.start")[2]?.target).toEqual({
      kind: "paths",
      paths: ["src/auth", "src/pages/login.tsx"],
      title: "Authentication",
    });
    form.chooseArea("Empty", [" "], 0);
    expect(store.startIssue).toBe("scope");

    form.choose("session");
    expect(store.startIssue).toBe("session");
    form.chooseSession("s1", "Login", 3, "Check the logout path.");
    form.addModel("openai", "gpt-5");
    await store.start();
    expect(sent("review.start")[3]).toMatchObject({
      target: { kind: "session", sessionId: "s1", title: "Login" },
      note: "Check the logout path.",
      models: [{ provider: "openai", model: "gpt-5" }],
    });

    // Each tab comes back on the choice the user left it with.
    form.openTab("changes", store.overview, store.suggestions);
    expect(form.choice).toBe("range");
    form.openTab("brief", store.overview, store.suggestions);
    expect(form.target).toEqual({ kind: "brief", text: "The sign-in form" });
    form.openTab("picks", store.overview, store.suggestions);
    expect(form.choice).toBe("session");
    store.dispose();
  });

  test("a folder without git opens on the agent's picks and takes the first area", async () => {
    const ready: ReviewSuggestions = {
      status: "ready",
      generatedAt: new Date().toISOString(),
      areas: [{ title: "Authentication", paths: ["src/auth"], reason: "Recent churn.", files: 4 }],
      lenses: [],
      sessions: [],
    };
    const none = { issue: "no-git" as const, files: 0, additions: 0, deletions: 0 };
    const noGit = overview({
      git: false,
      presets: REVIEW_PRESETS.map((kind) => ({ kind, ...none })),
      sessions: [],
    });
    const { host, sent } = createHost((command) =>
      command.type === "review.list" ? { runs: [] } : { overview: noGit, suggestions: ready },
    );
    const store = new ReviewStore(host);
    const form = store.form;
    await store.open();
    expect(sent("review.suggest")).toHaveLength(0);
    expect(store.generating).toBe(false);
    expect(form.tab).toBe("picks");
    expect(form.target).toEqual({ kind: "paths", paths: ["src/auth"], title: "Authentication" });

    form.choose("project");
    form.openTab("brief", store.overview, store.suggestions);
    expect(form.choice).toBe("brief");
    expect(store.startIssue).toBe("brief");
    form.openTab("picks", store.overview, store.suggestions);
    expect(form.choice).toBe("project");
    form.openTab("changes", store.overview, store.suggestions);
    expect(form.choice).toBe("range");
    await store.refresh();
    expect(form.choice).toBe("range");
    store.dispose();
  });

  test("opening the tab asks for suggestions when they are missing or out of date", async () => {
    const now = Date.parse("2026-06-15T12:00:00.000Z");
    const fresh: ReviewSuggestions = {
      status: "ready",
      generatedAt: "2026-06-15T11:00:00.000Z",
      ...NO_SUGGESTIONS,
    };
    expect(suggestionsStale(null, null, now)).toBe(true);
    expect(suggestionsStale({ ...fresh, status: "failed" }, null, now)).toBe(true);
    expect(suggestionsStale({ ...fresh, status: "running" }, null, now)).toBe(false);
    expect(suggestionsStale({ ...fresh, generatedAt: "soon" }, null, now)).toBe(true);
    expect(suggestionsStale(fresh, overview(), now)).toBe(false);
    expect(suggestionsStale(fresh, overview(), now + SUGGESTIONS_TTL_MS)).toBe(true);
    const later = overview({
      sessions: [{ id: "s2", title: "Billing", updatedAt: "2026-06-15T11:30:00.000Z", files: 2 }],
    });
    expect(suggestionsStale(fresh, later, now)).toBe(true);

    const { host, sent } = createHost((command) => {
      if (command.type === "review.suggest") {
        return { suggestions: { status: "running", ...NO_SUGGESTIONS } };
      }
      return command.type === "review.list" ? { runs: [] } : { overview: overview() };
    });
    const store = new ReviewStore(host);
    expect(store.generating).toBe(true);
    await store.open();
    expect(sent("review.suggest")).toHaveLength(1);
    expect(sent("review.suggest")[0]).toMatchObject({ language: "ru" });
    store.dispose();
  });

  test("keeps custom lenses for good and lets the user drop them", () => {
    const { host } = createHost(() => ({}));
    const form = new ReviewStore(host).form;
    expect(form.saveCustomLens("  ", "nothing")).toBe(false);
    expect(form.saveCustomLens(" Money math ", " Trace every amount to its rounding. ")).toBe(true);
    expect(form.saveCustomLens("money MATH", "Check currency conversion.")).toBe(true);
    expect(form.customLenses).toHaveLength(1);
    const lens = form.customLenses[0];
    if (!lens) throw new Error("expected a custom lens");
    expect(lens.title).toBe("Money math");
    expect(lens.instructions).toBe("Check currency conversion.");
    expect(form.lenses.map((item) => item.id)).toEqual(["correctness", "security", lens.id]);
    expect(localStorage.getItem(CUSTOM_LENSES_KEY)).toContain("Money math");

    const reopened = new ReviewStore(host).form;
    expect(reopened.customLenses).toEqual([lens]);
    expect(reopened.lenses).toHaveLength(2);
    reopened.toggleCustomLens(lens.id);
    reopened.toggleLens("correctness");
    reopened.toggleLens("security");
    expect(reopened.lenses).toEqual([lens]);
    reopened.toggleCustomLens(lens.id);
    expect(reopened.lenses).toEqual([lens]);
    reopened.removeCustomLens(lens.id);
    expect(reopened.lenses).toEqual([{ kind: "builtin", id: "correctness" }]);
    expect(localStorage.getItem(CUSTOM_LENSES_KEY)).toBe("[]");
  });

  test("turns a suggested lens on for the run and keeps it for good on request", () => {
    const { host } = createHost(() => ({}));
    const form = new ReviewStore(host).form;
    const wording = { title: "Wording", instructions: "Flag unclear sentences." };
    const transient = { kind: "custom", id: "suggested_1", ...wording };
    form.toggleSuggested(wording);
    expect(form.isSuggestedPicked("wording")).toBe(true);
    expect(form.lenses.at(-1)).toEqual(transient);
    form.toggleLens("correctness");
    form.toggleLens("security");
    form.toggleSuggested(wording);
    expect(form.lenses).toEqual([transient]);
    expect(localStorage.getItem(CUSTOM_LENSES_KEY)).toBeNull();

    expect(form.pinSuggested(wording)).toBe(true);
    expect(form.isSuggestedPicked("Wording")).toBe(false);
    expect(form.customLenses.map((lens) => lens.title)).toEqual(["Wording"]);
    expect(form.lenses).toHaveLength(1);
    expect(form.lenses[0]?.id).toBe(form.customLenses[0]?.id);
    expect(localStorage.getItem(CUSTOM_LENSES_KEY)).toContain("Wording");
  });

  test("follows a started run until it settles, then hands off a fix", async () => {
    let started = false;
    let polls = 0;
    const done = run({ status: "done", stage: "done", findings: [FINDING], score: 85 });
    const { host, sent, chats, opened } = createHost((command) => {
      if (command.type === "review.start") {
        started = true;
        return { run: run() };
      }
      if (command.type === "review.get") {
        polls += 1;
        return { run: polls < 3 ? run({ stage: "verify" }) : done };
      }
      if (command.type === "review.triage") return { run: done, handoff: "# Fix the findings" };
      if (command.type === "review.list") return { runs: [] };
      return { overview: overview(started && polls < 3 ? { activeRunId: "rv_one" } : {}) };
    });
    const store = new ReviewStore(host, 5);
    await store.refresh(true);
    expect(store.activeRun).toBeNull();
    await store.start();
    expect(store.runningId).toBe("rv_one");
    expect(store.startIssue).toBe("running");
    await store.start();
    expect(sent("review.start")).toHaveLength(1);

    store.closeRun();
    await until(() => store.runningId === null && !store.busy);
    expect(store.activeRun).toBeNull();
    expect(store.startIssue).toBeNull();
    await store.openRun("rv_one");
    expect(store.activeRun?.status).toBe("done");
    expect(store.fixable).toEqual(["f1"]);

    await store.triage(store.fixable, "fixing");
    expect(sent("review.triage")[0]).toMatchObject({
      id: "rv_one",
      findingIds: ["f1"],
      triage: "fixing",
    });
    expect(chats).toEqual(["# Fix the findings"]);
    store.openFile("src/pay.ts", 2);
    expect(opened).toEqual(["src/pay.ts:2"]);
    await store.deleteRun("rv_one");
    expect(store.activeRun).toBeNull();
    store.dispose();
  });

  test("opens a review that is already running and can stop it", async () => {
    let stopped = false;
    const { host, sent } = createHost((command) => {
      if (command.type === "review.stop") {
        stopped = true;
        return { run: run({ status: "stopped", incomplete: true }) };
      }
      if (command.type === "review.get") return { run: run() };
      if (command.type === "review.list") return { runs: [] };
      return { overview: overview(stopped ? {} : { activeRunId: "rv_one" }) };
    });
    const store = new ReviewStore(host, 5);
    await store.refresh(true);
    expect(store.activeRun?.id).toBe("rv_one");
    expect(store.runningId).toBe("rv_one");
    await store.stop();
    expect(store.runningId).toBeNull();
    expect(store.activeRun?.status).toBe("stopped");
    const polls = sent("review.get").length;
    await new Promise((resolve) => setTimeout(resolve, 30));
    expect(sent("review.get")).toHaveLength(polls);
    store.dispose();
  });

  test("polls scope suggestions until they settle and reports a failed request", async () => {
    const ready: ReviewSuggestions = {
      status: "ready",
      areas: [{ title: "Authentication", paths: ["src/auth"], reason: "Recent churn.", files: 4 }],
      lenses: [{ title: "Money math", instructions: "Trace every amount." }],
      sessions: [],
    };
    let asked = 0;
    let broken = false;
    const { host, sent } = createHost((command) => {
      if (broken) throw new Error("A review is already running.");
      if (command.type === "review.suggest") {
        return { suggestions: { status: "running", ...NO_SUGGESTIONS } };
      }
      if (command.type === "review.list") return { runs: [] };
      asked += 1;
      const suggestions: ReviewSuggestions =
        asked < 2 ? { status: "running", ...NO_SUGGESTIONS } : ready;
      return { overview: overview(), suggestions };
    });
    const store = new ReviewStore(host, 5);
    store.form.addModel("openai", "gpt-5");
    await store.suggest();
    expect(sent("review.suggest")[0]).toMatchObject({
      language: "ru",
      model: { provider: "openai", model: "gpt-5" },
    });
    expect(store.suggestions?.status).toBe("running");
    expect(store.generating).toBe(true);
    await until(() => store.suggestions?.status === "ready");
    expect(store.generating).toBe(false);
    const overviews = sent("review.overview").length;
    await new Promise((resolve) => setTimeout(resolve, 30));
    expect(sent("review.overview")).toHaveLength(overviews);
    expect(store.suggestions?.areas[0]?.title).toBe("Authentication");

    broken = true;
    await store.refresh();
    expect(store.error).toBe("A review is already running.");
    expect(store.busy).toBe(false);
    store.dispose();
  });
});

describe("review setup", () => {
  test("lays the change presets on a rail from the oldest start to uncommitted work", () => {
    const ready = { files: 2, additions: 3, deletions: 1 };
    const kinds = changeStations(REVIEW_PRESETS.map((kind) => ({ kind, ...ready }))).map(
      (preset) => preset.kind,
    );
    expect(kinds).toEqual(["since-release", "branch", "unpushed", "last-commit", "uncommitted"]);
    // Branch and release run on into the working tree; unpushed work ends at the last commit.
    expect(railSpan(kinds, 0)).toEqual({ from: 0, to: 4 });
    expect(railSpan(kinds, 2)).toEqual({ from: 2, to: 3 });
    expect(railSpan(kinds, 3)).toEqual({ from: 3, to: 3 });
    expect(railSpan(kinds, -1)).toBeNull();
    expect(changeStations(overview().presets).map((preset) => preset.kind)).toEqual([
      "last-commit",
    ]);
    expect(areaPaths([" a ", "a", "", "b"])).toEqual(["a", "b"]);
    expect(parseRange("a b c")).toBeNull();
    expect(parseRange("v1.0.0..HEAD")).toEqual({ from: "v1.0.0..HEAD" });
  });
});

describe("review labels", () => {
  test("every engine value has a label in the interface language", () => {
    const labels = [
      ...REVIEW_PRESETS.map(presetLabel),
      ...REVIEW_PRESETS.map((kind) => stationLabel(kind)),
      ...BUILTIN_LENSES.map(lensLabel),
      ...BUILTIN_LENSES.map(lensHint),
      ...REVIEW_MODES.map(modeLabel),
      ...REVIEW_MODES.map(modeHint),
      ...REVIEW_SEVERITIES.map(severityLabel),
      ...REVIEW_SKIP_REASONS.map(skipLabel),
      ...REVIEW_NOTE_CODES.map((code) => noteLabel({ code, detail: "7" })),
    ];
    for (const label of labels) expect(label.length).toBeGreaterThan(0);
    // The suite runs in Russian: a label equal to its English key would be a missing translation.
    expect(modeHint("single")).not.toBe("One reviewer covers every lens. Fast and cheap.");
    expect(stationLabel("unpushed")).not.toBe("Not pushed");
    expect(stationLabel("since-release", "v0.2.5")).toBe("v0.2.5");
    expect(stationLabel("branch", "origin/main")).toBe(stationLabel("branch"));
    expect(noteLabel({ code: "dropped", detail: "7" })).toContain("7");
    expect(noteLabel({ code: "dropped", detail: "7" })).not.toContain("{0}");
    expect(lensName("security")).toBe(lensLabel("security"));
    expect(lensName("Money math")).toBe("Money math");
    expect(lensName("toString")).toBe("toString");
    expect(startIssueLabel("preset", "no-upstream")).toBe(presetIssueLabel("no-upstream"));
    expect(startIssueLabel("range")).not.toBe(startIssueLabel("brief"));
    expect(startIssueLabel("scope")).not.toBe(startIssueLabel("brief"));
  });

  test("names a target the way the user set it", () => {
    expect(targetLabel({ kind: "project" })).toBe(t("Whole project"));
    expect(targetLabel({ kind: "last-commit" })).toBe(presetLabel("last-commit"));
    expect(targetLabel({ kind: "range", from: "main", to: "feature" })).toBe("main feature");
    expect(targetLabel({ kind: "paths", paths: ["src/auth", "docs"] })).toBe("src/auth, docs");
    expect(targetLabel({ kind: "paths", paths: ["src/auth"], title: "Auth" })).toBe("Auth");
    expect(targetLabel({ kind: "session", sessionId: "s1", title: "Login" })).toBe("Login");
    expect(targetLabel({ kind: "session", sessionId: "s1" })).toBe(t("Agent session"));
    expect(targetLabel({ kind: "brief", text: "The sign-in form" })).toBe("The sign-in form");
    expect(timeLabel("2026-06-15T10:00:00.000Z")).toContain("2026");
    expect(timeLabel("not a date")).toBe("");
  });
});
