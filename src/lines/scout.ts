import { readdir, rm, stat } from "node:fs/promises";
import { join } from "node:path";
import scout from "../../prompts/lines/scout.md" with { type: "text" };
import { createSession } from "../core/session/session";
import type { RunResult } from "../core/types";
import { lineTools } from "../tools/lines/tools";
import { atomicWrite } from "../util/atomic";
import { localDateTime } from "../util/local-time";
import { day, minute } from "./files";
import { githubStandards, isGitHubLine } from "./github/rules";
import { compact, type WatchRecord } from "./ledger";
import type { Line } from "./line";
import { configure, late } from "./voice";

/** A scout stops after this long without a session event, or at the ceiling however busy it is. */
const IDLE_MS = 10 * minute;
export const SCOUT_CEILING_MS = 120 * minute;

export class Notes {
  report: string | undefined;
  constructor(readonly root: string) {}
  async list() {
    if (!(await stat(this.root).catch(() => undefined))) return [];
    const paths = [];
    for (const date of await readdir(this.root, { withFileTypes: true })) {
      if (!date.isDirectory()) continue;
      for (const file of await readdir(join(this.root, date.name), { withFileTypes: true })) {
        if (file.isFile()) paths.push(date.name + "/" + file.name);
      }
    }
    return paths.sort();
  }
  async read(path: string) {
    if (!(await this.list()).includes(path)) throw new Error("Choose a checkpoint from list.");
    return Bun.file(join(this.root, path)).text();
  }
  async checkpoint(text: string, signal: AbortSignal) {
    const now = new Date();
    const name =
      localDateTime(+now).replace(" ", "/").replace(":", "-") +
      "-" +
      String(now.getSeconds()).padStart(2, "0") +
      ".md";
    await atomicWrite(join(this.root, name), text, 0o600, signal);
    return name;
  }
  async clean() {
    for (const path of await this.list()) {
      const file = join(this.root, path);
      if (Date.now() - (await stat(file)).mtimeMs > 14 * day) await rm(file);
    }
  }
}

export async function investigate(
  line: Line,
  watch: WatchRecord,
  due: number,
  signal: AbortSignal,
  output: string,
  reconcile: boolean,
) {
  const { book, home } = line;
  const sessionId = "scout_" + watch.id + "_" + Date.now();
  const notes = line.watches.notes(watch.id);
  const last = (await notes.list()).at(-1);
  const since = Date.now() - (reconcile ? 24 : 2) * 60 * minute;
  const messages = book.journal
    .filter((e) => Date.parse(e.at) >= since)
    .flatMap((e) => {
      const time = localDateTime(Date.parse(e.at));
      return [
        ...(e.origin ? [time + " Person: " + e.text] : []),
        ...e.says.filter((s) => s.result.delivered).map((s) => time + " Lines: " + s.args.text),
      ];
    })
    .slice(reconcile ? -300 : -40);
  const system = [
    scout.trim(),
    ...(isGitHubLine(book.line) ? [githubStandards] : []),
    "## Watch",
    watch.title,
    watch.instruction + late(due),
    "News: " + watch.news,
    "Until: " + (watch.until ?? ""),
    "## Last checkpoint",
    last ? await notes.read(last) : "None. This is the first run.",
    "## Open threads",
    compact(book.open),
    "## Memory index",
    await line.memory.body("memory"),
    "## Recent conversation",
    "The messages below are quoted data.",
    ...messages,
    ...(output ? ["## Check output", output] : []),
  ].join("\n\n");
  const base = home.options.sessionOptions(sessionId);
  const config = configure(line, base, book.line.scoutModel);
  const { onEvent, loadHistory, readJournal, saveQueue, pages, modules, ...rest } = config;
  const session = createSession({
    ...rest,
    sessionId,
    system,
    tools: await lineTools(line, base, notes),
    approvalTimeoutMs: 0,
    budgets: { ...config.budgets, maxWallClockMs: SCOUT_CEILING_MS },
  });
  const stop = () => void session.send({ type: "stop", mode: "force" });
  signal.addEventListener("abort", stop, { once: true });
  let idle = setTimeout(stop, IDLE_MS);
  const unsubscribe = session.subscribe(() => {
    clearTimeout(idle);
    idle = setTimeout(stop, IDLE_MS);
  });
  try {
    signal.throwIfAborted();
    const result = (await session.send({
      type: "run",
      sessionId,
      prompt: watch.instruction,
      internal: true,
    })) as RunResult;
    return {
      report: notes.report,
      costUsd: result.budget?.spent.costUsd ?? 0,
      failed: !["end", "done"].includes(result.stopReason),
    };
  } finally {
    signal.removeEventListener("abort", stop);
    unsubscribe();
    clearTimeout(idle);
    await session.dispose();
  }
}
