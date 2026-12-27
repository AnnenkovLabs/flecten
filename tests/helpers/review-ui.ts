import type { ReviewReply } from "../../shared/review";
import type { ReviewFinding, ReviewOverview, ReviewRun } from "../../shared/review-run";
import type { ReviewHost } from "../../ui/src/lib/review/store.svelte";

export type Command = Record<string, unknown>;

export function memoryStorage(): Storage {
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
export function createHost(reply: (command: Command) => ReviewReply) {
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

export function overview(overrides: Partial<ReviewOverview> = {}): ReviewOverview {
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
    dismissals: [],
    ...overrides,
  };
}

export function run(overrides: Partial<ReviewRun> = {}): ReviewRun {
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

export const FINDING: ReviewFinding = {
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

export const NO_SUGGESTIONS = { areas: [], lenses: [], sessions: [] };

export async function until(check: () => boolean): Promise<void> {
  for (let attempt = 0; attempt < 400; attempt += 1) {
    if (check()) return;
    await new Promise((resolve) => setTimeout(resolve, 5));
  }
  throw new Error("The store did not settle in time.");
}
