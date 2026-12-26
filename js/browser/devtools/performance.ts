import { join } from "node:path";
import type { CDPSession, Page } from "playwright-core";
import type { TabLog } from "../types";
import { pageCall } from "./format";
import { current, NAVIGATION, type NetworkDetail } from "./logs";
import observers from "./performance-page.js" with { type: "text" };
import { buildReport, type PageTimings, type Report, summarize } from "./report";
import { startTrace, stopTrace } from "./trace";
import { traceInsights } from "./trace-insights";

interface State {
  observed?: boolean;
  recording?: boolean;
  report?: Report;
}

const byPage = new WeakMap<Page, State>();

export interface PerformanceHost {
  page: Page;
  cdp: CDPSession;
  network: TabLog<NetworkDetail>;
  /** Folder for the raw traces. */
  dir: string;
}

function stateOf(page: Page): State {
  let state = byPage.get(page);
  if (!state) {
    state = {};
    byPage.set(page, state);
  }
  return state;
}

export function lastReport(page: Page): Report {
  const { report } = stateOf(page);
  if (!report)
    throw new Error('Nothing is recorded yet. Call browser_performance with operation "load".');
  return report;
}

/** Observers in the current document and in every later one. */
async function observe(page: Page): Promise<void> {
  const state = stateOf(page);
  const install = pageCall(observers, "install");
  if (!state.observed) {
    await page.addInitScript({ content: install });
    state.observed = true;
  }
  await page.evaluate(install);
}

async function finish({ page, cdp, network, dir }: PerformanceHost): Promise<string> {
  const state = stateOf(page);
  const path = join(dir, `trace-${Date.now()}.json`);
  let timings: PageTimings | undefined;
  try {
    timings = (await page.evaluate(pageCall(observers, "collect"))) as PageTimings;
  } finally {
    state.recording = false;
    // The trace must end even when the page cannot be read, or the next one cannot start.
    if (!timings) await stopTrace(cdp, path).catch(() => {});
  }
  const trace = traceInsights(await stopTrace(cdp, path));
  const requests = current(network)
    .filter((entry) => entry.kind !== NAVIGATION)
    .map((entry) => ({ url: entry.text, bytes: entry.bytes ?? 0 }));
  state.report = buildReport(timings, trace, requests);
  return summarize(state.report, path);
}

export async function startRecording(host: PerformanceHost): Promise<string> {
  const state = stateOf(host.page);
  if (state.recording)
    throw new Error('A recording is running. Call browser_performance with operation "stop".');
  await observe(host.page);
  await startTrace(host.cdp);
  state.recording = true;
  return 'Recording. Do the steps with browser_act, then call browser_performance with operation "stop".';
}

export async function stopRecording(host: PerformanceHost): Promise<string> {
  if (!stateOf(host.page).recording)
    throw new Error('No recording is running. Call browser_performance with operation "start".');
  return finish(host);
}

/** Reloads with an empty cache, waits until the page settles and reports. */
export async function recordLoad(host: PerformanceHost, signal: AbortSignal): Promise<string> {
  const { page, cdp } = host;
  if (stateOf(page).recording)
    throw new Error('A recording is running. Call browser_performance with operation "stop".');
  await observe(page);
  await cdp.send("Network.enable");
  await cdp.send("Network.setCacheDisabled", { cacheDisabled: true });
  try {
    await startTrace(cdp);
    stateOf(page).recording = true;
    try {
      signal.throwIfAborted();
      await page.reload({ waitUntil: "load", timeout: 45_000 });
      await page.waitForLoadState("networkidle", { timeout: 5_000 }).catch(() => {});
      await Bun.sleep(1_000);
    } catch (error) {
      stateOf(page).recording = false;
      await stopTrace(cdp, join(host.dir, `trace-${Date.now()}.json`)).catch(() => {});
      throw error;
    }
    return await finish(host);
  } finally {
    await cdp.send("Network.setCacheDisabled", { cacheDisabled: false }).catch(() => {});
  }
}
