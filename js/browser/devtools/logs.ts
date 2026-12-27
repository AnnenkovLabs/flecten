import type {
  CDPSession,
  ConsoleMessage,
  Page,
  Request,
  Response,
  WebSocket,
} from "playwright-core";
import type { BrowserLogEntry } from "../../../shared/browser";
import type { TabLog } from "../types";
import { plural } from "./format";

const KEEP = 1_000;
/** Entry kind that marks the start of a new document in both logs; its text is the address. */
export const NAVIGATION = "navigation";

export interface ConsoleDetail {
  /** Absent for uncaught errors and rejections. */
  message?: ConsoleMessage;
  text: string;
  stack?: string;
  location?: { url: string; line: number; column: number };
}

export interface NetworkDetail {
  request: Request;
  response?: Response;
  failure?: string;
  initiator?: string;
}

export interface TabLogs {
  console: TabLog<ConsoleDetail>;
  network: TabLog<NetworkDetail>;
  dispose(): void;
}

class Ring<Detail> implements TabLog<Detail> {
  private readonly list: BrowserLogEntry[] = [];
  private readonly details = new Map<number, Detail>();
  private next = 1;

  add(entry: Omit<BrowserLogEntry, "id" | "at">, detail?: Detail): BrowserLogEntry {
    const full = { id: this.next++, at: Date.now(), ...entry };
    this.list.push(full);
    if (detail) this.details.set(full.id, detail);
    if (this.list.length > KEEP) this.details.delete(this.list.shift()?.id ?? 0);
    return full;
  }

  entries(): readonly BrowserLogEntry[] {
    return this.list;
  }

  detail(id: number): Detail | undefined {
    return this.details.get(id);
  }
}

/** Entries of the current document, or everything with its navigation marks. */
export function current<D>(log: TabLog<D>, all = false): readonly BrowserLogEntry[] {
  const entries = log.entries();
  if (all) return entries;
  const from = entries.findLastIndex((entry) => entry.kind === NAVIGATION);
  return entries.slice(from + 1);
}

/** What broke in a tab since the given time, so that the agent knows to look. */
export function faultsSince(logs: TabLogs, at: number): string {
  const count = (
    entries: readonly BrowserLogEntry[],
    broken: (entry: BrowserLogEntry) => boolean,
  ) => entries.filter((entry) => entry.at >= at && broken(entry)).length;
  const errors = count(logs.console.entries(), (entry) => entry.kind === "error");
  const failed = count(logs.network.entries(), (entry) => entry.failed === true);
  const said = [
    ...(errors ? [`${plural(errors, "console error")} (browser_console)`] : []),
    ...(failed ? [`${plural(failed, "failed request")} (browser_network)`] : []),
  ];
  return said.length ? `New in the meantime: ${said.join(", ")}.` : "";
}

/** What only Chrome's own protocol tells: who started a request and why CORS stopped it. */
interface Extra {
  initiator?: string;
  blocked?: string;
}

interface CdpFrame {
  functionName: string;
  url: string;
  lineNumber: number;
  columnNumber: number;
}

function initiatorText(initiator: {
  type: string;
  url?: string;
  lineNumber?: number;
  stack?: { callFrames: CdpFrame[] };
}): string {
  const top = initiator.stack?.callFrames[0];
  if (top)
    return `${initiator.type}: ${top.functionName || "(anonymous)"} at ${top.url}:${top.lineNumber + 1}:${top.columnNumber + 1}`;
  if (!initiator.url) return initiator.type;
  return `${initiator.type}: ${initiator.url}${initiator.lineNumber === undefined ? "" : `:${initiator.lineNumber + 1}`}`;
}

function trim<K, V>(map: Map<K, V>): void {
  const first = map.keys().next();
  if (map.size > KEEP && !first.done) map.delete(first.value);
}

/** Call once per devtools tab before its first navigation. Never throws. */
export function watchLogs(page: Page): TabLogs {
  const consoleLog = new Ring<ConsoleDetail>();
  const network = new Ring<NetworkDetail>();
  const entryOf = new WeakMap<Request, BrowserLogEntry>();
  const extras = new Map<string, Extra>();
  const keys = new Map<string, string>();

  const extraFor = (key: string): Extra => {
    const extra = extras.get(key) ?? {};
    extras.set(key, extra);
    trim(extras);
    return extra;
  };

  const onConsole = (message: ConsoleMessage) => {
    const at = message.location();
    consoleLog.add(
      { kind: message.type(), text: message.text() },
      {
        message,
        text: message.text(),
        ...(at.url
          ? { location: { url: at.url, line: at.lineNumber + 1, column: at.columnNumber + 1 } }
          : {}),
      },
    );
  };
  const onError = (error: Error) => {
    const text = `Uncaught ${error.name || "Error"}: ${error.message}`;
    consoleLog.add(
      { kind: "error", text },
      { text, ...(error.stack ? { stack: error.stack } : {}) },
    );
  };
  const onRequest = (request: Request) => {
    if (
      request.isNavigationRequest() &&
      !request.redirectedFrom() &&
      request.frame() === page.mainFrame()
    ) {
      const mark = { kind: NAVIGATION, text: request.url() };
      consoleLog.add(mark);
      network.add(mark);
    }
    const entry = network.add(
      { kind: request.resourceType(), text: request.url(), method: request.method() },
      { request },
    );
    entryOf.set(request, entry);
  };
  const onResponse = (response: Response) => {
    const entry = entryOf.get(response.request());
    if (!entry) return;
    entry.status = response.status();
    entry.failed = response.status() >= 400;
    const detail = network.detail(entry.id);
    if (detail) detail.response = response;
  };
  const onFinished = (request: Request) => {
    const entry = entryOf.get(request);
    if (!entry) return;
    const end = request.timing().responseEnd;
    if (end >= 0) entry.ms = Math.round(end);
    request.sizes().then(
      (sizes) => {
        entry.bytes = Math.max(0, sizes.responseBodySize);
      },
      () => {}, // The page closed before the sizes arrived.
    );
  };
  const onFailed = (request: Request) => {
    const entry = entryOf.get(request);
    if (!entry) return;
    entry.failed = true;
    entry.ms = Math.max(0, Date.now() - entry.at);
    const detail = network.detail(entry.id);
    const failure = request.failure()?.errorText;
    if (detail && failure) detail.failure = failure;
  };

  // Playwright tells of a WebSocket apart from requests; `bytes` is what it received.
  const onSocket = (socket: WebSocket) => {
    const entry = network.add({ kind: "websocket", text: socket.url(), method: "GET" });
    socket.on("framereceived", ({ payload }) => {
      entry.bytes = (entry.bytes ?? 0) + Buffer.byteLength(payload);
    });
    socket.on("socketerror", () => {
      entry.failed = true;
    });
    socket.on("close", () => {
      entry.ms = Math.max(0, Date.now() - entry.at);
      entry.bytes ??= 0;
    });
  };

  page.on("websocket", onSocket);
  page.on("console", onConsole);
  page.on("pageerror", onError);
  page.on("request", onRequest);
  page.on("response", onResponse);
  page.on("requestfinished", onFinished);
  page.on("requestfailed", onFailed);

  const session: Promise<CDPSession | undefined> = page
    .context()
    .newCDPSession(page)
    .then(async (cdp) => {
      cdp.on("Network.requestWillBeSent", (event) => {
        const key = `${event.request.method} ${event.request.url}`;
        keys.set(event.requestId, key);
        trim(keys);
        extraFor(key).initiator = initiatorText(event.initiator);
      });
      cdp.on("Network.loadingFailed", (event) => {
        const key = keys.get(event.requestId);
        const reason = event.corsErrorStatus
          ? `CORS: ${event.corsErrorStatus.corsError} ${event.corsErrorStatus.failedParameter}`.trim()
          : event.blockedReason
            ? `blocked: ${event.blockedReason}`
            : undefined;
        if (key && reason) extraFor(key).blocked = reason;
      });
      await cdp.send("Network.enable");
      return cdp;
    })
    // Not Chrome, or the page is already gone: the logs work without the extras.
    .catch(() => undefined);

  // ponytail: extras are matched by method and address, so two equal requests share the latest
  // one; match by request id over a single CDP network log if that ever misleads.
  const withExtra: TabLog<NetworkDetail> = {
    entries: () => network.entries(),
    detail(id) {
      const detail = network.detail(id);
      if (!detail) return undefined;
      const extra = extras.get(`${detail.request.method()} ${detail.request.url()}`);
      const failure = extra?.blocked
        ? [extra.blocked, detail.failure].filter(Boolean).join(", ")
        : detail.failure;
      return {
        ...detail,
        ...(failure ? { failure } : {}),
        ...(extra?.initiator ? { initiator: extra.initiator } : {}),
      };
    },
  };

  return {
    console: consoleLog,
    network: withExtra,
    dispose() {
      page.off("websocket", onSocket);
      page.off("console", onConsole);
      page.off("pageerror", onError);
      page.off("request", onRequest);
      page.off("response", onResponse);
      page.off("requestfinished", onFinished);
      page.off("requestfailed", onFailed);
      void session.then((cdp) => cdp?.detach()).catch(() => {});
    },
  };
}
