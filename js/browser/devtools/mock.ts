import type { Page, Route } from "playwright-core";
import { clip, plural } from "./format";

export interface MockRule {
  match: string;
  method?: string | undefined;
  status?: number | undefined;
  headers?: Record<string, string> | undefined;
  body?: string | undefined;
  abort?: boolean | undefined;
  delayMs?: number | undefined;
  times?: number | undefined;
}

interface Mock extends MockRule {
  id: number;
  hits: number;
  handler(route: Route): Promise<void>;
}

const byPage = new WeakMap<Page, { next: number; mocks: Map<number, Mock> }>();

function stateOf(page: Page) {
  let state = byPage.get(page);
  if (!state) {
    state = { next: 1, mocks: new Map() };
    byPage.set(page, state);
  }
  return state;
}

/** Only a delay: the request goes on to the server afterwards. */
const passes = (rule: MockRule) =>
  !rule.abort && rule.status === undefined && rule.body === undefined && !rule.headers;

function describe(mock: Mock): string {
  const answer = mock.abort
    ? "abort"
    : passes(mock)
      ? "pass through"
      : `${mock.status ?? 200}${mock.body === undefined ? "" : ` with ${clip(mock.body, 60)}`}`;
  return [
    `#${mock.id} ${mock.method ?? "any method"} ${mock.match} -> ${answer}`,
    mock.delayMs ? `after ${mock.delayMs}ms` : "",
    `hit ${plural(mock.hits, "time")}`,
    mock.times ? `of ${mock.times}` : "",
  ]
    .filter(Boolean)
    .join(", ");
}

function isJson(text: string): boolean {
  try {
    JSON.parse(text);
    return true;
  } catch {
    return false;
  }
}

/** Response headers of a mock, with what CORS needs when the request is cross-origin. */
function answerHeaders(route: Route, rule: MockRule): Record<string, string> {
  const given = Object.fromEntries(
    Object.entries(rule.headers ?? {}).map(([name, value]) => [name.toLowerCase(), value]),
  );
  const origin = route.request().headers().origin;
  return {
    ...(rule.body === undefined
      ? {}
      : { "content-type": isJson(rule.body) ? "application/json" : "text/plain; charset=utf-8" }),
    ...(origin
      ? { "access-control-allow-origin": origin, "access-control-allow-credentials": "true" }
      : {}),
    ...given,
  };
}

export async function addMock(page: Page, rule: MockRule): Promise<string> {
  const state = stateOf(page);
  const mock: Mock = {
    ...rule,
    ...(rule.method ? { method: rule.method.toUpperCase() } : {}),
    id: state.next++,
    hits: 0,
    async handler(route) {
      if (mock.method && route.request().method() !== mock.method) return route.fallback();
      mock.hits += 1;
      if (mock.times && mock.hits >= mock.times) await page.unroute(mock.match, mock.handler);
      if (mock.delayMs) await Bun.sleep(mock.delayMs);
      // The page may be gone after the delay; the request then needs no answer.
      try {
        if (mock.abort) await route.abort("failed");
        else if (passes(mock)) await route.fallback();
        else
          await route.fulfill({
            status: mock.status ?? 200,
            headers: answerHeaders(route, mock),
            body: mock.body ?? "",
          });
      } catch {}
    },
  };
  await page.route(mock.match, mock.handler);
  state.mocks.set(mock.id, mock);
  return `Mock added: ${describe(mock)}. It answers matching requests from now on; reload or repeat the step to see it.`;
}

export function listMocks(page: Page): string {
  const mocks = [...stateOf(page).mocks.values()];
  return mocks.length ? mocks.map(describe).join("\n") : "No mocks in this tab.";
}

export async function removeMocks(page: Page, id?: number): Promise<string> {
  const { mocks } = stateOf(page);
  if (id !== undefined && !mocks.has(id))
    throw new Error(`No mock #${id}. Call browser_mock with operation "list".`);
  const gone = [...mocks.values()].filter((mock) => id === undefined || mock.id === id);
  for (const mock of gone) {
    await page.unroute(mock.match, mock.handler);
    mocks.delete(mock.id);
  }
  return `Removed ${plural(gone.length, "mock")}. ${plural(mocks.size, "mock")} left.`;
}
