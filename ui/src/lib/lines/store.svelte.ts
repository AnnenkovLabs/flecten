import { getContext } from "svelte";
import {
  type LinesContext,
  type LinesJournalEntry,
  type LinesLineState,
  linesSessionId,
} from "../../../../shared/lines";
import { promptPaths } from "../composer/attachments";
import { clearComposerDraft, composerDrafts } from "../composer/drafts.svelte";
import { inlineImageMentions } from "../composer/images";
import type { MentionSpan } from "../composer/prompt-document";
import type { Attachment } from "../composer/types";
import { onAgentEvent, requestAgent } from "../desktop";
import { t } from "../i18n.svelte";
import { phone } from "../phone.svelte";
import { placeKey } from "../place";
import { macPlatform } from "../platform";
import { browser } from "../remote/state.svelte";
import type { RunStore } from "../run.svelte";
import { selectProjectAt } from "../server/open";
import { toast } from "../toast.svelte";
import type { ThreadItem } from "../types";
import { createLine, type Identity, type LinesCommand, type Snapshot, snapshot } from "./api";
import { GitHubStore } from "./github.svelte";
import { openLineLink } from "./github-open";

export const linesKey = Symbol("lines");
export const useLines = () => getContext<LinesStore>(linesKey);
export function messageOrigin(voiceShare = 0) {
  return {
    device: browser ? (phone.current ? "phone" : "browser") : "desktop",
    input: voiceShare > 0 ? "voice" : "text",
    ...(voiceShare > 0 ? { voiceShare } : {}),
  } as const;
}

export class LinesStore {
  data = $state.raw<Snapshot>();
  readonly github = new GitHubStore();
  home = $derived.by(() => this.run.directories.entries.find((p) => p.lines));
  inside = $derived.by(
    () => !!this.home && this.#at(this.home, this.run.info?.cwd, this.run.info?.location),
  );
  list = $derived(this.data?.lines ?? []);
  current = $derived.by(() =>
    this.inside ? this.list.find((l) => l.sessionId === this.run.activeTask) : undefined,
  );
  owner = $derived.by(
    () =>
      this.run.sessions.find((s) => s.id === this.run.activeTask && s.origin === "lines")?.lineId,
  );
  inbox = $state(false);
  threadId = $state("");
  journalEntry = $state.raw<LinesJournalEntry>();
  panel = $state<"work" | "activity" | null>(null);
  share = $state.raw<{ anchor: HTMLElement; context: LinesContext }>();
  lastLine = $state("");
  #opened = "";
  selection = $state.raw<{ element: Element; text: string }>();
  private selectedText = "";
  sent = $state<
    { id: string; lineId: string; task: string; project: string; after?: string | undefined }[]
  >([]);
  sheet = $state<"new" | "settings" | "delete" | null>(null);
  target = $state("");
  jump = $state("");
  error = $state("");
  /** The line whose end is in front of the person: nothing of it is unread. */
  watching = $state("");
  #told = new Map<string, string>();
  #generation = 0;
  #attempted = "";
  /** Where Code leads back to; a folder of another computer is named by its path and computer. */
  #previous: { root: string | null; cwd?: string; location?: string } = { root: null };
  #at(
    folder: { path: string; location?: string | undefined },
    cwd?: string,
    location?: string | null,
  ) {
    return (
      cwd !== undefined &&
      placeKey(folder.path, folder.location) === placeKey(cwd, location ?? undefined)
    );
  }
  #here() {
    const info = this.run.info;
    return {
      root: info?.projectRoot ?? null,
      ...(info?.location ? { cwd: info.cwd, location: info.location } : {}),
    };
  }
  #push = browser ? new URL(location.href).searchParams.get("chat") : null;
  constructor(
    readonly run: RunStore,
    readonly showAgent: () => Promise<boolean>,
    readonly editPage: (path: string) => void,
  ) {}
  find = (id?: string) => this.list.find((l) => l.line.id === id);
  unread = (item: LinesLineState) => (item.line.id === this.watching ? 0 : item.unread);
  /** Tells the server how many messages are still unread, so every device agrees. */
  read = (item: LinesLineState, left = 0) => {
    const call = `${item.unread}:${left}`;
    if (item.unread <= left || this.#told.get(item.line.id) === call) return;
    this.#told.set(item.line.id, call);
    requestAgent({
      type: "lines.read",
      lineId: item.line.id,
      unread: left,
      known: item.unread,
    }).catch(() => this.#told.delete(item.line.id));
  };
  connect() {
    const selection = () => {
      const range = document.getSelection();
      const element = range?.anchorNode?.parentElement?.closest(".thread-item");
      this.selection =
        element && range && !range.isCollapsed && element.contains(range.focusNode)
          ? { element, text: range.toString() }
          : undefined;
      if (this.selection) this.selectedText = this.selection.text;
      else if (!document.activeElement?.closest(".composer")) this.selectedText = "";
    };
    document.addEventListener("selectionchange", selection);
    const detach = onAgentEvent((event) => {
      if (event.type === "status") void this.refresh();
      if (
        event.type === "project.changed" &&
        !(this.home && this.#at(this.home, event.cwd, event.location))
      )
        this.inbox = false;
      if (event.type === "line.open") void openLineLink(this, event);
      if (event.type === "lines.changed") {
        this.#generation++;
        this.apply(event);
      }
    });
    return () => {
      detach();
      document.removeEventListener("selectionchange", selection);
    };
  }
  mentions(mentions: MentionSpan[]) {
    if (this.inside || !this.run.info?.projectRoot || mentions.some((m) => m.kind === "line"))
      return [];
    return this.list.map(({ line }) => ({
      kind: "line" as const,
      path: line.id,
      label: line.name,
      line,
    }));
  }
  async forward(
    chip: MentionSpan,
    source: string,
    voiceShare: number,
    mentions: readonly MentionSpan[],
    attachments: readonly Attachment[],
  ) {
    const project = this.run.info?.cwd ?? "";
    const task = this.run.activeTask;
    const draft = composerDrafts.task;
    const after = this.run.history.items.at(-1)?.id;
    const text = source.slice(0, chip.start) + source.slice(chip.end);
    // The chip leaves the text, so every image after it moves back by its length.
    const images = mentions
      .filter((m) => m.kind === "image")
      .map((m) => (m.start < chip.start ? m : { ...m, start: m.start - (chip.end - chip.start) }));
    const context: LinesContext = {
      kind: "chat",
      project,
      sessionId: task,
      title: this.run.title.slice(0, 200),
      text: this.selectedText,
    };
    if (
      !(await this.send({
        type: "lines.send",
        lineId: chip.path,
        text,
        context: [context],
        origin: messageOrigin(voiceShare),
        attachments: promptPaths(attachments, images),
        inlineImages: inlineImageMentions(images),
      }))
    ) {
      toast.error(this.error);
      return false;
    }
    // The first note replaces the start screen, whose new prompt input reads the saved draft.
    clearComposerDraft(draft);
    this.sent.push({ id: crypto.randomUUID(), lineId: chip.path, task, project, after });
    this.lastLine = chip.path;
    this.selectedText = "";
    return true;
  }
  withSent(items: ThreadItem[]) {
    const result = [...items];
    for (const note of this.sent.toReversed()) {
      if (note.task !== this.run.activeTask || note.project !== this.run.info?.cwd) continue;
      const line = this.find(note.lineId);
      if (!line) continue;
      const index = items.findIndex((i) => i.id === note.after);
      result.splice(index + 1, 0, {
        kind: "answer",
        id: note.id,
        text: "",
        lineCard: { kind: "sent", name: line.line.name, sessionId: line.sessionId },
      });
    }
    return result;
  }
  private apply(value: unknown) {
    const result = snapshot.safeParse(value);
    if (!result.success) {
      this.error = t("The core returned an invalid response.");
      return;
    }
    this.error = "";
    this.data = result.data;
    for (const item of this.list) if (!item.unread) this.#told.delete(item.line.id);
  }
  /** Makes sure the lines are loaded, for a request that arrives before Lines was ever opened. */
  async ready() {
    if (!this.data) await this.refresh();
  }
  async refresh() {
    const generation = ++this.#generation;
    try {
      const response = await requestAgent({ type: "lines.state" });
      if (generation === this.#generation) this.apply(response);
    } catch (error) {
      if (generation === this.#generation) this.error = String(error);
    }
  }
  reconcile() {
    if (!this.data) void this.refresh();
    if (!this.home || !this.data || !this.run.info) return;
    if (this.#push) {
      const target = this.list.find((item) => item.line.name === this.#push);
      this.#push = null;
      const url = new URL(location.href);
      url.searchParams.delete("chat");
      history.replaceState(history.state, "", url);
      if (target) {
        void this.open(target.sessionId);
        return;
      }
    }
    if (this.run.openingTask) return;

    const first = this.list[0];
    if (!this.inside || this.current) this.#attempted = "";
    else if (first && this.#attempted !== first.sessionId && !this.run.directories.switching) {
      this.#attempted = first.sessionId;
      void this.run.selectTask(first.sessionId);
    }
  }
  async send(command: LinesCommand) {
    try {
      this.error = "";
      await requestAgent(command);
      return true;
    } catch (error) {
      const cause = error instanceof Error ? error.message : String(error);
      this.error =
        cause === "Too much attached. Select less." ||
        cause === "The files changed since. Undo it by hand."
          ? t(cause)
          : cause;
      return false;
    }
  }
  async create(input: Identity) {
    try {
      const line = await createLine(input);
      this.sheet = null;
      if (!this.find(line.id)) await this.refresh();
      if (!this.home) await this.run.directories.refresh();
      await this.open(linesSessionId(line.id));
    } catch (error) {
      this.error = String(error);
    }
  }
  settings(id: string, remove = false) {
    this.target = id;
    this.sheet = remove ? "delete" : "settings";
  }
  showActivity(id: string, entry?: LinesJournalEntry) {
    this.target = id;
    this.journalEntry = entry;
    this.panel = "activity";
  }
  async showInbox() {
    if (!(await this.showAgent())) return;
    this.inbox = true;
    if (!this.inside && this.home) {
      this.#previous = this.#here();
      await this.navigate(this.home.path, this.list[0]?.sessionId);
    }
  }
  /** Opens Lines on the line shown last, or the first one. */
  async enter() {
    if (!this.data) await this.refresh();
    const line = this.list.find((l) => l.sessionId === this.#opened) ?? this.list[0];
    if (line) return this.open(line.sessionId);
    this.sheet = "new";
  }
  async open(sessionId: string, threadId = "") {
    if (!this.home || !(await this.showAgent())) return;
    this.#opened = sessionId;
    this.inbox = false;
    this.threadId = threadId;
    if (!this.inside) this.#previous = this.#here();
    await this.navigate(this.home.path, sessionId);
    if (!threadId) return;
    this.target = this.list.find((l) => l.sessionId === sessionId)?.line.id ?? "";
    this.panel = "work";
  }
  async code() {
    if (!(await this.showAgent())) return;
    this.inbox = false;
    if (this.inside) await this.navigate(this.#previous.root, undefined, this.#previous);
  }
  async navigate(
    path: string | null,
    sessionId?: string,
    from?: { cwd?: string; location?: string },
  ) {
    this.panel = null;
    this.sheet = null;
    const location =
      from?.location ?? this.run.directories.entries.find((p) => p.path === path)?.location;
    const info = this.run.info;
    if (path !== null && sessionId && this.#at({ path, location }, info?.cwd, info?.location))
      return this.run.selectTask(sessionId);
    if (this.run.ide.dirty) {
      toast.show(t("Save or close modified files in the IDE before switching projects"));
      return;
    }
    try {
      await selectProjectAt(
        { path: from?.cwd ?? path ?? undefined, projectRoot: path, location },
        sessionId,
      );
    } catch (error) {
      toast.error(String(error));
    }
  }
  shortcut(event: KeyboardEvent) {
    if (
      event.defaultPrevented ||
      event.isComposing ||
      phone.current ||
      document.querySelector("dialog[open],:popover-open:not([role=tooltip])")
    )
      return;
    const modifier = (macPlatform ? event.metaKey : event.ctrlKey) && !event.altKey;
    if (event.shiftKey) {
      if (modifier && event.key.toLowerCase() === "n") {
        event.preventDefault();
        this.sheet = "new";
      }
      return;
    }
    let index = -1;
    if (modifier) index = ["1", "2", "3", "4", "5", "6", "7", "8", "9"].indexOf(event.key);
    if (event.altKey && !event.metaKey && !event.ctrlKey) {
      const current = this.current ? this.list.indexOf(this.current) : -1;
      if (event.key === "ArrowDown") index = current + 1;
      if (event.key === "ArrowUp") index = current < 0 ? this.list.length - 1 : current - 1;
    }
    const line = this.list[index];
    if (!line) return;
    event.preventDefault();
    void this.open(line.sessionId);
  }
}
