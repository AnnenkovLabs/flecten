import { bytes, clip, fileName, ms, plural } from "./format";
import type { TraceInsights } from "./trace-insights";

export const INSIGHTS = [
  "lcp",
  "cls",
  "interaction",
  "long-tasks",
  "render-blocking",
  "forced-layouts",
  "third-parties",
  "transfers",
] as const;
export type InsightName = (typeof INSIGHTS)[number];

export interface PageTimings {
  url: string;
  ttfb: number;
  domContentLoaded: number;
  load: number;
  fcp: number | null;
  lcp: {
    time: number;
    element: string;
    url: string;
    requestStart: number | null;
    responseEnd: number | null;
  } | null;
  cls: number;
  shifts: string[];
  interaction: {
    type: string;
    target: string;
    duration: number;
    inputDelay: number;
    processing: number;
  } | null;
  renderBlocking: { url: string; duration: number; end: number }[];
  uncompressed: { url: string; bytes: number }[];
  oversized: string[];
}

export interface Finding {
  name: InsightName;
  /** Estimated milliseconds to win; 0 when there is nothing to fix. */
  worth: number;
  headline: string;
  detail: string[];
}

export interface Report {
  verdicts: string;
  findings: Finding[];
}

/** Published "good" and "poor" limits of web.dev. */
const LIMITS = {
  LCP: [2_500, 4_000],
  FCP: [1_800, 3_000],
  TTFB: [800, 1_800],
  CLS: [0.1, 0.25],
  INP: [200, 500],
  "blocking time": [200, 600],
} as const;

function verdict(name: keyof typeof LIMITS, value: number | undefined): string {
  if (value === undefined) return `${name} not measured`;
  const [good, poor] = LIMITS[name];
  const shown = name === "CLS" ? value.toFixed(3) : ms(value);
  const word =
    value <= good
      ? "good"
      : `${value > poor ? "POOR" : "needs work"}, good is up to ${name === "CLS" ? good : ms(good)}`;
  return `${name} ${shown} (${word})`;
}

/** Last two labels of a host name, a close enough idea of "the same site". */
function site(url: string): string {
  try {
    const host = new URL(url).hostname;
    const labels = host.split(".");
    return labels.length <= 2 || Number.isInteger(Number(labels.at(-1)))
      ? host
      : labels.slice(-2).join(".");
  } catch {
    return "";
  }
}

const address = (url: string) => clip(url, 100);

function lcpFinding(timings: PageTimings): Finding {
  const { lcp, ttfb } = timings;
  if (!lcp)
    return { name: "lcp", worth: 0, headline: "No largest paint was recorded.", detail: [] };
  const phases: [string, number][] =
    lcp.requestStart !== null && lcp.responseEnd !== null
      ? [
          ["time to first byte", ttfb],
          ["resource load delay", Math.max(0, lcp.requestStart - ttfb)],
          ["resource load", Math.max(0, lcp.responseEnd - lcp.requestStart)],
          ["render delay", Math.max(0, lcp.time - lcp.responseEnd)],
        ]
      : [
          ["time to first byte", ttfb],
          ["render delay", Math.max(0, lcp.time - ttfb)],
        ];
  const largest = phases.reduce((a, b) => (a[1] >= b[1] ? a : b));
  return {
    name: "lcp",
    worth: Math.max(0, lcp.time - LIMITS.LCP[0]) * 2,
    headline: `LCP element ${lcp.element}${lcp.url ? ` (${fileName(lcp.url)})` : ""}: the longest phase is ${largest[0]}, ${ms(largest[1])} of ${ms(lcp.time)}.`,
    detail: [
      `LCP ${ms(lcp.time)}, element ${lcp.element}`,
      ...(lcp.url ? [`Resource ${address(lcp.url)}`] : []),
      ...phases.map(([name, time]) => `  ${name}: ${ms(time)}`),
      "Load delay: preload the resource or put it in the HTML. Render delay: remove render-blocking files and long tasks before it.",
    ],
  };
}

function thirdParties(timings: PageTimings, trace: TraceInsights, requests: Transfer[]): Finding {
  const own = site(timings.url);
  const groups = new Map<string, { bytes: number; count: number; time: number }>();
  const of = (url: string) => {
    const name = site(url);
    if (!name || name === own) return undefined;
    const group = groups.get(name) ?? { bytes: 0, count: 0, time: 0 };
    groups.set(name, group);
    return group;
  };
  for (const request of requests) {
    const group = of(request.url);
    if (!group) continue;
    group.bytes += request.bytes;
    group.count += 1;
  }
  for (const [url, time] of trace.scripts) {
    const group = of(url);
    if (group) group.time += time;
  }
  const sorted = [...groups].sort((a, b) => b[1].time - a[1].time || b[1].bytes - a[1].bytes);
  const time = sorted.reduce((sum, [, group]) => sum + group.time, 0);
  return {
    name: "third-parties",
    worth: time,
    headline: sorted[0]
      ? `${sorted.length} third parties take ${ms(time)} of script time; the heaviest is ${sorted[0][0]} (${ms(sorted[0][1].time)}, ${bytes(sorted[0][1].bytes)}). Defer or drop it.`
      : "No third parties.",
    detail: sorted
      .slice(0, 15)
      .map(
        ([name, group]) =>
          `${name}: ${group.count} requests, ${bytes(group.bytes)}, script ${ms(group.time)}`,
      ),
  };
}

export interface Transfer {
  url: string;
  bytes: number;
}

function transfers(timings: PageTimings, requests: Transfer[]): Finding {
  const largest = [...requests].sort((a, b) => b.bytes - a.bytes).slice(0, 8);
  const saved = timings.uncompressed.reduce((sum, file) => sum + file.bytes * 0.7, 0);
  const total = requests.reduce((sum, request) => sum + request.bytes, 0);
  const advice = [
    saved
      ? `compress ${timings.uncompressed.length} text files to save about ${bytes(Math.round(saved))}`
      : "",
    timings.oversized.length ? `resize ${timings.oversized.length} oversized images` : "",
  ].filter(Boolean);
  return {
    name: "transfers",
    // Time on a 1.6 Mbit connection.
    worth: saved / 200 + timings.oversized.length * 100,
    headline: `${bytes(total)} transferred in ${requests.length} requests${advice.length ? `; ${advice.join(", ")}` : ""}.`,
    detail: [
      "Largest:",
      ...largest.map((file) => `  ${bytes(file.bytes)} ${address(file.url)}`),
      ...timings.uncompressed.map(
        (file) => `Sent uncompressed: ${bytes(file.bytes)} ${address(file.url)}`,
      ),
      ...timings.oversized.map((image) => `Oversized image: ${image}`),
    ],
  };
}

export function buildReport(
  timings: PageTimings,
  trace: TraceInsights,
  requests: Transfer[],
): Report {
  const { interaction, renderBlocking, cls, ttfb } = timings;
  const blockingGain = Math.max(0, ...renderBlocking.map((file) => file.end - ttfb));
  const forced = trace.forced.reduce((sum, item) => sum + item.total, 0);
  const first = trace.longTasks[0];
  const findings: Finding[] = [
    lcpFinding(timings),
    {
      name: "cls",
      worth: cls > LIMITS.CLS[0] ? cls * 4_000 : 0,
      headline: cls
        ? `Layout shifts add up to ${cls.toFixed(3)}; first: ${timings.shifts[0] ?? "unknown"}. Reserve the space before the content arrives.`
        : "Nothing shifted.",
      detail: timings.shifts,
    },
    {
      name: "interaction",
      worth: interaction ? Math.max(0, interaction.duration - LIMITS.INP[0]) * 3 : 0,
      headline: interaction
        ? `Slowest interaction: ${interaction.type} on ${interaction.target}, ${ms(interaction.duration)}.`
        : "No interaction was recorded. Use operation start, act on the page, then stop.",
      detail: interaction
        ? [
            `${interaction.type} on ${interaction.target}: ${ms(interaction.duration)}`,
            `  input delay ${ms(interaction.inputDelay)}`,
            `  processing ${ms(interaction.processing)}`,
            `  presentation ${ms(Math.max(0, interaction.duration - interaction.inputDelay - interaction.processing))}`,
          ]
        : [],
    },
    {
      name: "long-tasks",
      worth: trace.blocking,
      headline: first
        ? `${plural(trace.longTasks.length, "long task")} block the main thread ${ms(trace.blocking)}; the longest is ${ms(first.duration)} in ${first.culprit}. Split or defer it.`
        : "No task over 50ms.",
      detail: trace.longTasks
        .slice(0, 10)
        .map(
          (task) =>
            `at ${ms(task.start)}: ${ms(task.duration)} in ${task.culprit}${task.work ? ` (${task.work})` : ""}`,
        ),
    },
    {
      name: "render-blocking",
      worth: blockingGain,
      headline: renderBlocking.length
        ? `${renderBlocking.length} render-blocking requests delay the first paint by up to ${ms(blockingGain)}: ${renderBlocking
            .slice(0, 3)
            .map((file) => fileName(file.url))
            .join(", ")}. Defer scripts, inline critical CSS.`
        : "Nothing blocks rendering.",
      detail: renderBlocking.map(
        (file) => `${ms(file.duration)}, done at ${ms(file.end)}: ${address(file.url)}`,
      ),
    },
    {
      name: "forced-layouts",
      worth: forced,
      headline: trace.forced[0]
        ? `Scripts force layout for ${ms(forced)}, most in ${trace.forced[0].where} (${plural(trace.forced[0].count, "time")}). Read sizes before writing styles.`
        : "No forced layouts.",
      detail: trace.forced
        .slice(0, 10)
        .map((item) => `${item.where}: ${plural(item.count, "time")}, ${ms(item.total)}`),
    },
    thirdParties(timings, trace, requests),
    transfers(timings, requests),
  ];
  return {
    verdicts: [
      verdict("LCP", timings.lcp?.time),
      verdict("CLS", cls),
      verdict("INP", interaction?.duration),
      verdict("FCP", timings.fcp ?? undefined),
      verdict("TTFB", ttfb),
      verdict("blocking time", trace.blocking),
      `load ${ms(timings.load)}`,
    ].join(", "),
    findings: findings.sort((a, b) => b.worth - a.worth),
  };
}

export function summarize(report: Report, tracePath: string): string {
  const top = report.findings.filter((finding) => finding.worth >= 20).slice(0, 3);
  const others = report.findings.filter((finding) => !top.includes(finding));
  return [
    report.verdicts,
    "",
    ...(top.length
      ? top.map(
          (finding, index) => `${index + 1}. [${finding.name}] ${clip(finding.headline, 320)}`,
        )
      : ["Nothing worth fixing was found in this recording."]),
    "",
    `More: browser_performance with operation "insight" and name ${[...top, ...others].map((finding) => finding.name).join(", ")}.`,
    `Raw trace: ${tracePath}`,
  ].join("\n");
}

export function insight(report: Report, name: InsightName): string {
  const finding = report.findings.find((item) => item.name === name);
  if (!finding) return "No such insight.";
  return [finding.headline, ...finding.detail].join("\n");
}
