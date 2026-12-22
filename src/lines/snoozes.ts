import { z } from "zod";
import snoozed from "../../prompts/lines/snoozed.md" with { type: "text" };
import { type LinesSnoozeUntil, LinesSnoozeUntilSchema } from "../../shared/lines";
import { localDateTime } from "../util/local-time";
import { minute } from "./files";
import type { Line } from "./line";
import { render } from "./memory";

const Snooze = z.object({
  toolCallId: z.string(),
  until: LinesSnoozeUntilSchema,
  text: z.string(),
  sent: z.string(),
  ready: z.boolean().default(false),
});
export class Snoozes {
  items;
  constructor(private line: Line) {
    this.items = line.book.files.read("snoozes.json", Snooze.array(), []);
  }
  private save() {
    this.line.home.changed();
    return this.line.book.files.save("snoozes.json", this.items);
  }
  async set(toolCallId: string, until: LinesSnoozeUntil) {
    const { book, home } = this.line;
    const entry = book.journal.findLast((e) => e.says.some((s) => s.id === toolCallId));
    const say = entry?.says.find((s) => s.id === toolCallId);
    if (!say || !entry) throw new Error("Unknown message");
    const { device, lastActiveAt } = home.presence.value;
    this.items = this.items.filter((s) => s.toolCallId !== toolCallId);
    this.items.push({
      toolCallId,
      until,
      text: say.args.text,
      sent: say.at ?? entry.at,
      ready:
        "desk" in until &&
        device === "desktop" &&
        !!lastActiveAt &&
        Date.now() - Date.parse(lastActiveAt) < 10 * minute,
    });
    await this.save();
    await this.fire(Date.now());
  }
  async fire(now: number, desk = false, back = false) {
    const due = this.items.filter(
      ({ until, ready }) =>
        ready || ("at" in until ? Date.parse(until.at) <= now : "desk" in until ? desk : back),
    );
    if (!due.length) return;
    if (this.line.paused) {
      for (const item of due) item.ready = true;
      await this.save();
      return;
    }
    this.items = this.items.filter((item) => !due.includes(item));
    await this.save();
    for (const item of due) {
      const prompt = render(snoozed, {
        time: localDateTime(now),
        sent: localDateTime(Date.parse(item.sent)),
        text: item.text,
      });
      this.line.home.background(this.line.internal("snooze", "reminder", prompt));
    }
  }
}
