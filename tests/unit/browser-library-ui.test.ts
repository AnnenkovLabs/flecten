import { describe, expect, test } from "bun:test";
import type {
  ExtensionBuild,
  ExtensionOffer,
  LoginItem,
  Visit,
} from "../../shared/browser-library";
import { WORDS } from "../../src/browser/extensions/permissions";
import {
  failureOf,
  installPlan,
  permissionGroups,
} from "../../ui/src/lib/browser-library/extensions";
import { folderOf } from "../../ui/src/lib/browser-library/folder";
import {
  clearSince,
  dayKind,
  groupByDay,
  startOfDay,
  webAddress,
} from "../../ui/src/lib/browser-library/history";
import {
  codeGroups,
  draftOf,
  filterLogins,
  secondsLeft,
} from "../../ui/src/lib/browser-library/logins";
import { PERMISSION_WORDS, permissionText } from "../../ui/src/lib/browser-library/permissions";
import { i18n } from "../../ui/src/lib/i18n.svelte";

const { registerSecretClipboard } = require("../../shell/secret-clipboard.mjs") as {
  registerSecretClipboard(parts: object): void;
};

const login = (id: string, over: Partial<LoginItem> = {}): LoginItem => ({
  id,
  title: id,
  sites: [`${id}.example`],
  username: "",
  hasPassword: true,
  hasCode: false,
  hasNotes: false,
  hasPrevious: false,
  passkeys: 0,
  use: "ask",
  weak: false,
  reused: false,
  createdAt: 0,
  changedAt: 0,
  ...over,
});

const build = (mode: ExtensionBuild["mode"], permissions: string[] = []): ExtensionBuild => ({
  mode,
  source: "chrome-web-store",
  match: "original",
  from: mode,
  version: "1",
  pending: false,
  permissions: permissions.map((id) => ({ id })),
  hasPopup: false,
  hasOptions: false,
});

const offer = (...builds: ExtensionBuild[]): ExtensionOffer => ({
  extension: { id: "x", name: "X", description: "", enabled: true, builds },
  candidates: [],
  adaptable: true,
});

describe("one-time code", () => {
  test("counts down to the change and never below zero", () => {
    expect(secondsLeft(30_000, 100)).toBe(30);
    expect(secondsLeft(30_000, 29_001)).toBe(1);
    expect(secondsLeft(30_000, 45_000)).toBe(0);
  });

  test("is shown in two groups", () => {
    expect(codeGroups("123456")).toEqual(["123", "456"]);
    expect(codeGroups("1234567")).toEqual(["1234", "567"]);
  });
});

test("logins are found by title, username or site, and by needing attention", () => {
  const all = [login("github", { username: "Octo" }), login("bank", { reused: true })];
  const ids = (found: LoginItem[]) => found.map(({ id }) => id);
  expect(ids(filterLogins(all, " octo ", false))).toEqual(["github"]);
  expect(ids(filterLogins(all, "bank.example", false))).toEqual(["bank"]);
  expect(ids(filterLogins(all, "", true))).toEqual(["bank"]);
});

test("visits are grouped by the local day and periods start where they say", () => {
  const now = new Date(2026, 11, 24, 15, 0).getTime();
  const visit = (at: number): Visit => ({
    id: String(at),
    at,
    url: "https://a.example/",
    title: "",
    sessionId: "s",
    by: "agent",
  });
  const late = new Date(2026, 11, 23, 23, 59).getTime();
  const days = groupByDay([visit(now), visit(startOfDay(now)), visit(late)]);
  expect(days.map((day) => day.visits.length)).toEqual([2, 1]);
  expect(days.map((day) => dayKind(day.day, now))).toEqual(["today", "yesterday"]);
  expect(clearSince("all", now)).toBe(0);
  expect(clearSince("today", now)).toBe(startOfDay(now));
  expect(clearSince("hour", now)).toBe(now - 3_600_000);
  expect(webAddress("chrome-extension://abc/popup.html")).toBeUndefined();
  expect(webAddress("https://a.example/")?.host).toBe("a.example");
});

test("an install asks for the second package only when the offer lacks it", () => {
  const pair = offer(build("devtools"), build("browse"));
  expect(installPlan(pair, "both", "")).toEqual({ modes: ["browse", "devtools"] });
  const one = offer(build("devtools"));
  expect(installPlan(one, "devtools", "")).toEqual({ modes: ["devtools"] });
  expect(installPlan(one, "both", " ")).toBeUndefined();
  expect(installPlan(one, "browse", "adapt")).toEqual({ modes: ["browse"], other: "adapt" });
});

test("packages that ask for the same are named once", () => {
  i18n.locale = "en";
  const same = permissionGroups([
    build("devtools", ["tabs", "cookies"]),
    build("browse", ["cookies", "tabs"]),
  ]);
  expect(same).toEqual([
    {
      modes: ["devtools", "browse"],
      permissions: ["See your open tabs and their addresses", "Read and change cookies"],
    },
  ]);
  expect(permissionGroups([build("devtools", ["a"]), build("browse", [])])).toHaveLength(2);
});

test("a chosen folder is found from one of its files", () => {
  expect(folderOf("/home/me/ext/src/a.js", "ext/src/a.js")).toBe("/home/me/ext");
  expect(folderOf("C:\\me\\ext\\a.js", "ext/a.js")).toBe("C:\\me\\ext");
});

test("a copied secret is taken back only while the clipboard still holds it", () => {
  let board = "";
  const handlers = new Map<string, (event: unknown, text: unknown) => boolean>();
  const quit: (() => void)[] = [];
  registerSecretClipboard({
    app: { on: (_name: string, run: () => void) => quit.push(run) },
    clipboard: {
      readText: () => board,
      writeText: (text: string) => {
        board = text;
      },
      clear: () => {
        board = "";
      },
    },
    ipcMain: {
      handle: (name: string, run: (event: unknown, text: unknown) => boolean) =>
        handlers.set(name, run),
    },
    isTrusted: (event: unknown) => event === "window",
  });
  const copy = handlers.get("flecten:copy-secret");
  expect(copy?.("page", "secret")).toBe(false);
  expect(board).toBe("");
  expect(copy?.("window", "secret")).toBe(true);
  quit[0]?.();
  expect(board).toBe("");
  copy?.("window", "secret");
  board = "something else";
  quit[0]?.();
  expect(board).toBe("something else");
});

test("a login keeps its profile through a change of anything else", () => {
  expect(draftOf(login("a", { profile: "work" })).profile).toBe("work");
  expect("profile" in draftOf(login("a"))).toBe(false);
});

test("a build that failed is sent again the way it was sent", () => {
  const extension = { id: "x", builds: [{ mode: "devtools" }] } as never;
  const failed = (mode: "browse" | "devtools") => ({
    extension,
    failedBuild: { mode, reason: "no" },
  });
  expect(failureOf(failed("devtools"))?.again).toEqual({ action: "extensions.update", id: "x" });
  expect(failureOf(failed("browse"), "adapt")?.again).toEqual({
    action: "extensions.pair",
    id: "x",
    other: "adapt",
  });
  expect(failureOf(failed("browse"))?.again).toBeUndefined();
  expect(failureOf({ extension })).toBeUndefined();
});

test("every permission the runtime words has words in the window", () => {
  i18n.locale = "en";
  const worded = Object.keys(WORDS).filter((id) => WORDS[id]);
  expect(Object.keys(PERMISSION_WORDS).sort()).toEqual(worded.sort());
  expect(permissionText({ id: "sites" })).toBe("Read and change data on all websites");
  expect(permissionText({ id: "sites", sites: ["a.test", "b.test"], more: 3 })).toBe(
    "Read and change data on a.test, b.test and 3 more",
  );
  expect(permissionText({ id: "constructor" })).toBe('Use "constructor"');
});
