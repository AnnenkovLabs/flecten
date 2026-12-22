import { basename } from "node:path";
import packageJson from "../../package.json";
import memory from "../../prompts/lines/home/memory.md" with { type: "text" };
import persona from "../../prompts/lines/home/persona.md" with { type: "text" };
import profile from "../../prompts/lines/home/profile.md" with { type: "text" };
import lands from "../../prompts/lines/home/what-lands.md" with { type: "text" };
import lineTemplate from "../../prompts/lines/line.md" with { type: "text" };
import lineChanged from "../../prompts/lines/line-changed.md" with { type: "text" };
import changed from "../../prompts/lines/memory-changed.md" with { type: "text" };
import system from "../../prompts/lines/system.md" with { type: "text" };
import time from "../../prompts/time/environment.md" with { type: "text" };
import { LINES_ATLAS_FOLDER, type LinesFeedback, type LinesLine } from "../../shared/lines";
import { splitPage } from "../atlas/frontmatter";
import type { Space } from "../atlas/space";
import { localDate, localDay, timeZoneLabel } from "../util/local-time";
import { linePrompt } from "./github/rules";
import type { Ledger } from "./ledger";
import { flectenSource } from "./source";

const pages = [
  ["persona", "Persona", persona],
  ["profile", "Profile", profile],
  ["memory", "Memory index", memory],
  ["what-lands", "What lands", lands],
] as const;
export function render(template: string, values: Record<string, string>) {
  return template
    .trim()
    .split("{{")
    .map((part, index) => {
      if (!index) return part;
      const end = part.indexOf("}}");
      return values[part.slice(0, end)] + part.slice(end + 2);
    })
    .join("");
}
export class Memory {
  readonly folder;
  private pending = new Map<string, string>();
  private own = new Map<string, string>();
  private frozen: Promise<string> | undefined;
  private described = "";
  private rules = 0;
  constructor(
    private book: Ledger,
    private space: Space,
    private lines: () => LinesLine[],
  ) {
    this.folder = LINES_ATLAS_FOLDER + "/" + book.line.id + "/";
  }

  async create() {
    const signal = AbortSignal.timeout(20000);
    const entries = (await this.space.catalog(signal)).entries;
    for (const [name, , template] of pages) {
      const path = this.folder + name + ".md";
      if (!entries.some((e) => e.path === path))
        await this.space.agentWrite(
          path,
          render(template, { name: this.book.line.name }),
          this.book.sessionId,
          "Initial memory",
          signal,
        );
    }
  }

  async body(name: string) {
    const page = await this.space.read(this.folder + name + ".md", AbortSignal.timeout(20000));
    return splitPage(page.text).body;
  }

  private description() {
    const line = this.book.line;
    const projects = (value: LinesLine) =>
      value.projects?.map((path) => basename(path)).join(", ") ?? "All projects";
    const source = flectenSource();
    return render(lineTemplate, {
      id: line.id,
      name: line.name,
      folder: this.folder,
      projects: projects(line),
      source: source
        ? `\`${source}\` (version ${packageJson.version})`
        : "not part of this install",
      role: line.role || "Not set yet. Ask what they want you for when it matters.",
      others:
        this.lines()
          .filter((other) => line.id !== other.id)
          .map(
            (other) =>
              `- ${other.name} (${other.id}): ${projects(other)}. ${other.role.slice(0, 200)}`,
          )
          .join("\n") || "None.",
    });
  }

  compact() {
    this.frozen = undefined;
    this.pending.clear();
  }
  prompt(cwd: string) {
    const rules = linePrompt(this.book.line);
    // Turning GitHub on or off is the one settings change that rewrites the prompt at once.
    if (rules.length !== this.rules) this.frozen = undefined;
    this.rules = rules.length;
    if (!this.frozen) this.described = this.description();
    this.frozen ??= Promise.all([
      system.trim(),
      ...rules,
      this.described,
      ...pages.map(async ([name, title]) => "## " + title + "\n\n" + (await this.body(name))),
      [
        "# Environment",
        "",
        "Working directory: " + cwd,
        "Platform: " + process.platform,
        render(time, { date: localDay(), zone: timeZoneLabel() }),
      ].join("\n"),
    ]).then((parts) => parts.join("\n\n"));
    return this.frozen;
  }

  async changed(path: string, byTool = false) {
    if (!this.frozen) return;
    if (path !== "lines.json" && !path.startsWith(this.folder) && !path.startsWith("lines/memory/"))
      return;
    if (path === "lines.json") {
      const text = this.description();
      // Most saves of lines.json change nothing the line knows about itself.
      if (text !== this.described)
        this.pending.set(
          path,
          render(lineChanged, { text: text.replace("## Your line", "").trim() }),
        );
      this.described = text;
      return;
    }
    const page = await this.space.read(path, AbortSignal.timeout(20000)).catch(() => undefined);
    if (page && this.own.get(path) === page.revision) return;
    if (byTool && page) this.own.set(path, page.revision);
    this.pending.set(
      path,
      render(changed, {
        path,
        author: byTool ? "Lines" : "the person",
        text: page?.text ?? "",
      }),
    );
  }
  async notices() {
    const notes = [...this.pending.values()].map((text) => ({ kind: "notice" as const, text }));
    this.pending.clear();
    const pending = this.book.journal.filter((e) => e.notice);
    for (const entry of pending) {
      if (entry.notice) notes.push({ kind: "notice", text: entry.notice });
      delete entry.notice;
    }
    if (pending.length) await this.book.save("journal");
    return notes;
  }

  async feedback(id: string, value: LinesFeedback, reason?: string) {
    const entry = this.book.journal.find((e) => e.says.some((s) => s.id === id));
    const say = entry?.says.find((s) => s.id === id);
    if (!entry || !say) throw new Error("Unknown message");
    const path = this.folder + "what-lands.md";
    const signal = AbortSignal.timeout(20000);
    const page = await this.space.read(path, signal);
    const line =
      `- ${localDate()}: ${value === "like" ? "liked" : "disliked"}: ${say.args.text.slice(0, 80)}${reason ? " (" + reason + ")" : ""}`
        .split("\n")
        .join(" ");
    const rows = page.text.trimEnd().split("\n");
    const index = say.feedbackLine ? rows.indexOf(say.feedbackLine) : -1;
    if (index === -1) rows.push(line);
    else rows[index] = line;
    await this.space.write(path, rows.join("\n") + "\n", page.revision, signal);
    entry.feedback = value;
    entry.feedbackReason = reason;
    say.feedbackLine = line;
    say.result.feedback = value;
    await this.book.save("journal");
  }
}
