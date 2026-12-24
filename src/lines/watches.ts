import { readdir } from "node:fs/promises";
import { join } from "node:path";
import { z } from "zod";
import reconcile from "../../prompts/lines/reconcile.md" with { type: "text" };
import { LinesWatchSchema } from "../../shared/lines";
import { isValidSessionId } from "../store/events/index";
import { localDate } from "../util/local-time";
import { action } from "./actions";
import { day, identifier, iso, minute } from "./files";
import { Watch, type WatchRecord } from "./ledger";
import type { Line } from "./line";
import { investigate, Notes, SCOUT_CEILING_MS } from "./scout";

const fields = LinesWatchSchema.pick({
  title: true,
  instruction: true,
  news: true,
  until: true,
  when: true,
  respectRest: true,
  enabled: true,
});
const WatchInput = fields.extend({
  id: z.string().optional(),
  check: LinesWatchSchema.shape.check,
});
export const WatchTool = z.strictObject({
  operation: z.enum(["list", "create", "update", "pause", "resume", "delete", "run_now"]),
  id: z.string().optional(),
  watch: fields
    .partial()
    .extend({ respectRest: z.boolean().optional(), enabled: z.boolean().optional() })
    .strict()
    .optional(),
});
/** What each change to a watch is called in the activity list. */
const ACTS = {
  update: "watch.updated",
  pause: "watch.paused",
  resume: "watch.resumed",
  delete: "watch.deleted",
} as const;
async function check(input: NonNullable<WatchRecord["check"]>, signal: AbortSignal) {
  const command =
    process.platform === "win32"
      ? ["powershell", "-Command", input.command]
      : [process.env.SHELL || "/bin/sh", "-lc", input.command];
  const child = Bun.spawn(command, {
    ...(input.cwd ? { cwd: input.cwd } : {}),
    stdout: "pipe",
    stderr: "ignore",
    signal: AbortSignal.any([signal, AbortSignal.timeout((input.timeoutSeconds ?? 30) * 1000)]),
  });
  let text = "";
  const decoder = new TextDecoder();
  for await (const chunk of child.stdout)
    text = (text + decoder.decode(chunk, { stream: true })).slice(-4000);
  return (await child.exited) === 0 ? (text + decoder.decode()).slice(-4000) : null;
}

export class Watches {
  constructor(private line: Line) {}
  get book() {
    return this.line.book;
  }
  notes(id: string) {
    return new Notes(join(this.book.files.root, "scouts", id));
  }
  async clean() {
    const root = join(this.book.files.root, "scouts");
    for (const dir of await readdir(root, { withFileTypes: true }).catch(() => []))
      if (dir.isDirectory()) await this.notes(dir.name).clean();
  }

  get(id: string | undefined) {
    const watch = this.book.watches.find((w) => w.id === id);
    if (!watch) throw new Error("Unknown watch.");
    return watch;
  }
  async save(raw: unknown) {
    const input = WatchInput.parse(raw);
    const id = input.id ?? identifier(input.title, this.book.watches);
    if (!isValidSessionId(id) || id === "reconcile") throw new Error("Invalid watch id.");
    const prior = this.book.watches.find((w) => w.id === id);
    const next = Watch.parse({ createdAt: iso(), ...prior, ...input, check: input.check, id });
    if (prior) Object.assign(prior, next);
    else this.book.watches.push(next);
    await this.book.save("watches");
    return id;
  }
  async remove(id: string) {
    this.book.scouts.get(id)?.controller.abort();
    this.book.watches.splice(this.book.watches.indexOf(this.get(id)), 1);
    await this.book.save("watches");
  }
  async pause(remember: boolean) {
    for (const item of this.book.watches) {
      if (remember && item.enabled) this.book.channels.pausedWatches.push(item.id);
      item.enabled = false;
    }
    for (const scout of this.book.scouts.values()) scout.controller.abort();
    await this.book.save("watches", "channels");
  }
  async tool(input: z.infer<typeof WatchTool>) {
    const { operation, id } = input;
    if (operation === "list")
      return (
        this.book.watches
          .map(
            (w) =>
              `- ${w.id}: ${w.title} (${w.enabled ? "enabled" : "paused"})\n${w.instruction}\nNews: ${w.news}`,
          )
          .join("\n") || "None."
      );
    if (operation === "create") {
      if (id && this.book.watches.some((w) => w.id === id))
        throw new Error("Watch already exists. Use update.");
      const key = await this.save({ ...input.watch, id });
      const title = this.get(key).title;
      await action(
        this.book,
        title,
        "Created watch: " + title,
        { op: "watch", data: { id: key } },
        { act: "watch.created" },
      );
      return key;
    }
    const watch = this.get(id);
    const previous = structuredClone(watch);
    if (operation === "update") await this.save({ ...watch, ...input.watch });
    else if (operation === "delete") await this.remove(watch.id);
    else if (operation === "run_now") this.line.home.background(this.start(watch, Date.now()));
    else {
      watch.enabled = operation === "resume";
      if (!watch.enabled) this.book.scouts.get(watch.id)?.controller.abort();
      else watch.lastReportAt = iso();
      await this.book.save("watches");
    }
    if (operation !== "run_now")
      await action(
        this.book,
        watch.title,
        "Watch " + operation + ": " + watch.title,
        { op: "watch", data: { id: watch.id, previous } },
        { act: ACTS[operation] },
      );
    return operation === "update" ? watch.id : watch.title;
  }

  async tick(now: number) {
    for (const watch of this.book.watches) {
      if (!watch.enabled) continue;
      if (now - Date.parse(watch.lastReportAt ?? watch.createdAt) >= 14 * day) {
        watch.enabled = false;
        const reason = "Paused after 14 days without news";
        this.book.entry({
          kind: "watch",
          act: "watch.expired",
          watchId: watch.id,
          decision: "skipped",
          reason,
          source: watch.title,
        });
        this.book.digest.push({
          at: iso(),
          source: watch.title,
          text: reason,
          act: "watch.expired",
        });
        await this.book.save("journal", "watches", "digest");
        continue;
      }
      const { when } = watch;
      const last = Date.parse(watch.lastRunAt ?? watch.createdAt);
      let due = Infinity;
      if (watch.pendingAt) due = Date.parse(watch.pendingAt);
      else if ("every" in when)
        due =
          last +
          when.every.minutes * minute * (watch.emptyRuns >= 3 ? 4 : watch.emptyRuns >= 2 ? 2 : 1);
      else if ("daily" in when && when.daily.days.includes(new Date(now).getDay())) {
        const clock =
          when.daily.time === "rest_end"
            ? (this.line.home.presence.rhythm.days[new Date(now).getDay()]?.restTo ?? "09:00")
            : when.daily.time;
        const time = Date.parse(localDate(now) + "T" + clock);
        if (last < time) due = time;
      }
      if (due <= now) this.line.home.background(this.start(watch, due, watch.eventBody));
    }
  }

  reconcile(due: number) {
    return this.start(
      Watch.parse({
        id: "reconcile",
        title: "Reconcile",
        instruction: reconcile.trim(),
        news: "Memory and thread corrections",
        when: { event: "reconcile" },
        respectRest: false,
        createdAt: iso(),
      }),
      due,
      undefined,
      true,
    );
  }

  async start(watch: WatchRecord, due: number, body?: string, nightly = false) {
    const { book } = this.line;
    if (book.scouts.has(watch.id)) return;
    if (watch.respectRest && this.line.resting) {
      watch.pendingAt = iso(due);
      watch.eventBody = body;
      await book.save("watches");
      return;
    }
    watch.lastRunAt = iso();
    delete watch.pendingAt;
    delete watch.eventBody;
    const kind = nightly ? "reconcile" : "watch";
    const entry = book.entry({
      kind,
      watchId: watch.id,
      source: watch.title,
      reason: kind,
      decision: "woke",
    });
    if (this.line.paused) {
      entry.decision = "skipped";
      entry.reason = "paused";
      watch.lastResult = "skipped";
      await book.save("watches", "journal");
      return;
    }
    const controller = new AbortController();
    book.scouts.set(watch.id, { title: watch.title, controller });
    const signal = AbortSignal.any([
      controller.signal,
      this.line.signal,
      AbortSignal.timeout(SCOUT_CEILING_MS),
    ]);
    let report: string | undefined;
    try {
      await book.save("journal", "watches");
      const limit = AbortSignal.any([signal, AbortSignal.timeout(10 * minute)]);
      const output = watch.check ? await check(watch.check, limit).catch(() => null) : "";
      if (output === null) {
        watch.lastResult = "skipped";
        entry.decision = "skipped";
        entry.reason = "check";
        return;
      }
      const result = await investigate(
        this.line,
        watch,
        due,
        signal,
        [output, body].filter(Boolean).join("\n"),
        nightly,
      );
      entry.costUsd = result.costUsd;
      entry.costAt = iso();
      report = result.report;
      if (!report && result.failed) throw new Error("Scout failed");
      watch.failures = 0;
      watch.lastResult = report ? "reported" : "silent";
      entry.decision = report ? "woke" : "silent";
      if (report) {
        watch.emptyRuns = 0;
        watch.lastReportAt = iso();
      } else watch.emptyRuns++;
    } catch {
      watch.failures++;
      watch.lastResult = "failed";
      entry.decision = "failed";
    } finally {
      book.scouts.delete(watch.id);
      await book.save("watches", "journal");
    }
    if (report)
      await this.line.event(
        {
          kind,
          trust: nightly ? "peer" : "relay",
          source: watch.title,
          threadId: book.open.find((t) => t.watchId === watch.id)?.id,
          dedupeKey: entry.id,
          body: report,
        },
        due,
        entry,
      );
  }
}
