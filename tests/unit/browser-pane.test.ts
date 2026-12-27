import { afterEach, beforeEach, describe, expect, test } from "bun:test";
import { type BrowserState, FILE_CHOICE_MAX_BYTES } from "../../shared/browser";
import { setLocale } from "../../ui/src/lib/i18n.svelte";

const { addressTarget } = await import("../../ui/src/lib/browser/address");
const { fitPage, keyInput, pagePoint, textParts } = await import("../../ui/src/lib/browser/input");
const { stepText } = await import("../../ui/src/lib/browser/steps");
const { asksPerson, requestLines } = await import("../../ui/src/lib/browser/requests");
const { BrowserStore } = await import("../../ui/src/lib/browser/store.svelte");

type Sent = Record<string, unknown>;
let sent: Sent[] = [];
let answer: Sent = {};
const listeners = new Set<(event: unknown) => void>();
const globals = globalThis as { window?: unknown };

beforeEach(() => {
  sent = [];
  answer = {};
  globals.window = {
    desktop: {
      agent: {
        send(command: Sent) {
          sent.push(command);
          if (command.requestId) {
            queueMicrotask(() => {
              for (const listener of listeners)
                listener({
                  type: "response",
                  requestId: command.requestId,
                  ok: true,
                  browser: answer,
                });
            });
          }
          return true;
        },
        onEvent(listener: (event: unknown) => void) {
          listeners.add(listener);
          return () => listeners.delete(listener);
        },
      },
    },
  };
});

afterEach(() => {
  delete globals.window;
  listeners.clear();
});

const state = (patch: Partial<BrowserState> = {}): BrowserState => ({
  sessionId: "chat",
  status: "open",
  mode: "browse",
  pages: [],
  canGoBack: false,
  canGoForward: false,
  viewport: { width: 1280, height: 800 },
  openedBy: "agent",
  control: "agent",
  agentWaits: false,
  extensions: true,
  profile: "",
  ...patch,
});

describe("address field", () => {
  test("opens addresses and searches for everything else", () => {
    expect(addressTarget("  ")).toBe("");
    expect(addressTarget("example.com/a?b=1")).toBe("https://example.com/a?b=1");
    expect(addressTarget("http://example.com")).toBe("http://example.com");
    expect(addressTarget("about:blank")).toBe("about:blank");
    expect(addressTarget("localhost:5173/x")).toBe("http://localhost:5173/x");
    expect(addressTarget("127.0.0.1:8080")).toBe("http://127.0.0.1:8080");
    expect(addressTarget("svelte")).toBe("https://duckduckgo.com/?q=svelte");
    expect(addressTarget("what is 2.5")).toBe("https://duckduckgo.com/?q=what%20is%202.5");
  });
});

describe("input on the page", () => {
  test("fits the picture and maps the pointer back to page pixels", () => {
    const page = { width: 1000, height: 500 };
    expect(fitPage({ width: 500, height: 500 }, page)).toEqual({ width: 500, height: 250 });
    // It fills the pane, also past the page's own size.
    expect(fitPage({ width: 3000, height: 3000 }, page)).toEqual({ width: 3000, height: 1500 });
    const drawn = { left: 10, top: 20, width: 500, height: 250 };
    expect(pagePoint({ clientX: 260, clientY: 145 }, drawn, page)).toEqual({ x: 500, y: 250 });
    expect(pagePoint({ clientX: 0, clientY: 999 }, drawn, page)).toEqual({ x: 0, y: 500 });
  });

  test("turns key presses into page input", () => {
    const press = (key: string, code = "", held: Partial<KeyboardEvent> = {}) =>
      keyInput({
        key,
        code,
        ctrlKey: false,
        metaKey: false,
        altKey: false,
        shiftKey: false,
        getModifierState: () => false,
        ...held,
      });
    expect(press("a")).toEqual({ kind: "key", key: "a" });
    expect(press("ы")).toEqual({ kind: "text", text: "ы" });
    expect(press("ф", "KeyA", { ctrlKey: true })).toEqual({ kind: "key", key: "Control+a" });
    expect(press("Tab", "Tab", { shiftKey: true })).toEqual({ kind: "key", key: "Shift+Tab" });
    expect(press("Shift", "ShiftLeft")).toBeNull();
  });

  test("says the step in words", () => {
    expect(stepText({ do: "click", subject: "Sign in" })).toContain("Sign in");
    expect(stepText({ do: "something-new" })).not.toContain("something-new");
  });
});

describe("request card", () => {
  test("folds a finished call into one line per request", () => {
    setLocale("en");
    const asked = (kind: string, outcome: string) => ({ kind, site: "a.example", outcome });
    expect(
      requestLines({
        handoffs: [asked("sign-in", "done"), asked("code", "declined"), asked("pay", "done")],
      }),
    ).toEqual([]);
    expect(
      requestLines({ handoffs: [asked("sign-in", "done"), asked("code", "timeout")] }),
    ).toEqual([
      { done: true, text: "Signed in on a.example" },
      { done: false, text: "No answer" },
    ]);
    expect(requestLines({ taken: 1 })).toEqual([]);
    expect(asksPerson({ steps: [{ do: "click" }, { do: "handoff" }] })).toBeTrue();
    expect(asksPerson({ steps: [{ do: "click" }] })).toBeFalse();
  });
});

describe("browser store", () => {
  test("gives a new listener the latest picture and every later one", () => {
    const store = new BrowserStore();
    store.handle({ kind: "frame", sessionId: "chat", pageId: 1, data: "one" });
    const seen: string[] = [];
    const stop = store.subscribe("chat", (frame) => seen.push(frame.data));
    store.handle({ kind: "frame", sessionId: "chat", pageId: 1, data: "two" });
    store.handle({ kind: "frame", sessionId: "other", pageId: 1, data: "no" });
    stop();
    store.handle({ kind: "frame", sessionId: "chat", pageId: 1, data: "three" });
    expect(seen).toEqual(["one", "two"]);
  });

  test("shows the agent's browser once and marks a waiting handoff", () => {
    const store = new BrowserStore();
    store.handle({ kind: "state", state: state({ openedBy: "person" }) });
    expect(store.mark("chat")).toBeNull();
    store.handle({ kind: "state", state: state() });
    expect(store.mark("chat")).toBe("active");
    store.markRevealed("chat");
    expect(store.needsReveal("chat")).toBeFalse();
    expect(store.mark("chat")).toBeNull();
    store.handle({
      kind: "state",
      state: state({
        handoff: { id: "h", kind: "sign-in", text: "Sign in", site: "a.example", pageId: 1 },
      }),
    });
    expect(store.mark("chat")).toBe("waiting");
  });

  test("sends commands flat and reads the reply", async () => {
    const store = new BrowserStore();
    answer = { state: state(), offerImport: true };
    await store.sync("chat");
    expect(sent[0]).toMatchObject({ type: "browser", action: "state", sessionId: "chat" });
    expect(store.states.chat?.status).toBe("open");
    expect(store.offerImport).toBeTrue();

    store.declineImport();
    expect(sent[1]).toEqual({ type: "browser", noReply: true, action: "logins.offered" });
    expect(store.offerImport).toBeFalse();

    answer = { state: null };
    await store.sync("chat");
    expect(store.states.chat).toBeUndefined();
  });

  test("sends chosen files in pieces, in order, and cancels what is too large", async () => {
    const store = new BrowserStore();
    const large = "a".repeat(2 * 1024 * 1024 + 1);
    await store.choose("chat", "c", [new File([large], "large.txt"), new File([], "empty")]);
    expect(sent.map((command) => command.end)).toEqual([undefined, undefined, undefined, "send"]);
    const pieces = sent.slice(0, 3).map((command) => command.piece as Record<string, string>);
    expect(pieces.map((piece) => [piece.file, atob(piece.data ?? "").length])).toEqual([
      [0, 2 * 1024 * 1024],
      [0, 1],
      [1, 0],
    ]);

    sent = [];
    await store.choose("chat", "c", [{ size: FILE_CHOICE_MAX_BYTES } as File]);
    expect(sent).toMatchObject([{ action: "files", id: "c", end: "cancel" }]);
  });
});

test("a long paste is split between characters and loses nothing", () => {
  expect(textParts("")).toEqual([]);
  expect(textParts("ab😀cd", 3)).toEqual(["ab", "😀c", "d"]);
  expect(textParts("a".repeat(100_010)).map((part) => part.length)).toEqual([100_000, 10]);
});
