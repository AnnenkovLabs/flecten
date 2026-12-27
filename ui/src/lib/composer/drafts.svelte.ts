import { untrack } from "svelte";
import { t } from "../i18n.svelte";
import { toast } from "../toast.svelte";
import { moveDraft, updateDraft } from "../ui-polish";
import { DraftStorage } from "./draft-storage";
import { type MentionSpan, type PromptSnapshot, promptContent } from "./prompt-document";
import type { Attachment } from "./types";

/** Unsent composer text per task, so switching tasks keeps what was typed in each. */
interface ComposerDrafts {
  task: string;
  values: Record<string, string>;
  documents: Record<string, PromptSnapshot>;
  attachments: Record<string, Attachment[]>;
  /** Explicit insertion from another surface, distinct from normal editor updates. */
  insertion: number;
}

let project = "";
let restoredTask: string | null = null;
const loaded = new Set<string>();
const transient = new Set<string>();
const moves = new Set<(from: string, to: string) => void>();
const storage = new DraftStorage(undefined, () =>
  toast.error(
    t("Could not save your draft. Keep this window open and free up storage, then try again."),
  ),
);

export function composerProject(): string {
  return project;
}

/** The draft of a task in a folder that is not necessarily the one in front. */
export function draftKey(place: string, task: string): string {
  return JSON.stringify([place, task]);
}

export function composerTaskKey(task: string): string {
  return draftKey(project, task);
}

export function composerEditKey(task: string): string {
  const key = composerTaskKey(task);
  transient.add(key);
  return key;
}

export const composerDrafts = $state<ComposerDrafts>({
  task: composerTaskKey("current"),
  values: {},
  documents: {},
  attachments: {},
  insertion: 0,
});

/** The draft of a task whose composer stands beside the one in front; returns its key. */
export function openComposerDraft(task: string): string {
  const key = composerTaskKey(task);
  restore(key);
  return key;
}

export function setComposerTask(task: string): void {
  storage.flush();
  const key = composerTaskKey(task);
  restore(key);
  composerDrafts.task = key;
  if (project) storage.focus(project, task);
}

export function setComposerProject(cwd: string): void {
  if (cwd === project) return;
  const initial = project === "" ? composerDrafts.task : null;
  storage.flush();
  project = cwd;
  restoredTask = storage.focus(project);
  const key = composerTaskKey("current");
  restore(key);
  if (
    initial &&
    (composerDrafts.documents[initial] || composerDrafts.attachments[initial]?.length)
  ) {
    const typed = composerDrafts.documents[initial];
    if (typed) appendDraft(key, typed);
    writeComposerAttachments(key, [
      ...(composerDrafts.attachments[key] ?? []),
      ...(composerDrafts.attachments[initial] ?? []),
    ]);
    clearComposerDraft(initial);
    restoredTask = null;
    storage.focus(project, "current");
  }
  composerDrafts.task = key;
}

/** Puts a draft below what its task already holds, with its mentions. */
function appendDraft(key: string, typed: PromptSnapshot): void {
  const saved = composerDrafts.documents[key];
  const prefix = saved?.text ? `${saved.text}\n\n` : "";
  writeComposerDraft(
    prefix + typed.text,
    [
      ...(saved?.mentions ?? []),
      ...typed.mentions.map((mention) => ({
        ...mention,
        start: mention.start + prefix.length,
        end: mention.end + prefix.length,
      })),
    ],
    key,
    saved?.text ? joinDocs(saved, typed) : typed.doc,
  );
}

interface SentDraft {
  document: PromptSnapshot;
  attachments: Attachment[];
}

let handed: SentDraft | null = null;

/** The composer names what it is about to clear, so a refused message can be given back. */
export function handOver<T>(draft: SentDraft, send: () => T): T {
  handed = draft;
  try {
    return send();
  } finally {
    handed = null;
  }
}

/** Takes what the composer is handing to this task; the result puts it back into its draft. */
export function takeHandedDraft(task: string): (() => void) | undefined {
  const draft = handed;
  handed = null;
  if (!draft) return undefined;
  const key = composerTaskKey(task);
  return () => {
    restore(key);
    if (draft.document.text) appendDraft(key, draft.document);
    writeComposerAttachments(key, [
      ...draft.attachments,
      ...(composerDrafts.attachments[key] ?? []),
    ]);
    composerDrafts.insertion++;
  };
}

/** The rich form of two drafts joined by an empty line, when either has one. */
export function joinDocs(first: PromptSnapshot, second: PromptSnapshot): PromptSnapshot["doc"] {
  if (!first.doc && !second.doc) return undefined;
  const blocks = (draft: PromptSnapshot) =>
    (draft.doc ?? promptContent(draft.text, draft.mentions)).content ?? [];
  return { type: "doc", content: [...blocks(first), { type: "paragraph" }, ...blocks(second)] };
}

export function savedComposerTask(): string | null {
  return restoredTask === "current" ? null : restoredTask;
}

export function listenComposerDrafts(): () => void {
  return storage.listen(window);
}

function restore(key: string): void {
  if (loaded.has(key)) return;
  loaded.add(key);
  const saved = storage.read(key);
  if (!saved) return;
  composerDrafts.documents[key] = saved.document;
  composerDrafts.values[key] = saved.document.text;
  composerDrafts.attachments[key] = saved.attachments.map(({ path, ...attachment }) =>
    path === undefined ? attachment : { ...attachment, path },
  );
}

function persist(task: string): void {
  if (transient.has(task)) return;
  untrack(() => {
    const document = composerDrafts.documents[task] ?? { text: "", mentions: [] };
    const attachments = (composerDrafts.attachments[task] ?? []).map(
      ({ id, name, size, kind, path }) => ({ id, name, size, kind, ...(path ? { path } : {}) }),
    );
    storage.write(
      task,
      document.text.length || attachments.length ? { document, attachments } : null,
    );
  });
}

export function writeComposerDraft(
  text: string,
  mentions: MentionSpan[] = [],
  task = composerDrafts.task,
  doc?: PromptSnapshot["doc"],
): void {
  const previous = untrack(() => composerDrafts.documents[task]);
  if (
    (previous?.text ?? "") === text &&
    (!text || (previous?.mentions === mentions && previous?.doc === doc))
  )
    return;
  if (text.length > 0) composerDrafts.documents[task] = { text, mentions, ...(doc ? { doc } : {}) };
  else delete composerDrafts.documents[task];
  composerDrafts.values = updateDraft(composerDrafts.values, task, text);
  persist(task);
  if (!text) storage.flush();
}

/** A file picker may resolve after navigation. Its files still belong to the task that opened it. */
export function writeComposerAttachments(task: string, attachments: Attachment[]): void {
  const previous = untrack(() => composerDrafts.attachments[task]);
  if (previous === attachments || (!previous?.length && !attachments.length)) return;
  if (attachments.length > 0) composerDrafts.attachments[task] = attachments;
  else delete composerDrafts.attachments[task];
  persist(task);
}

export function moveComposerDraft(from: string, to: string): void {
  if (from === to) return;
  const document = composerDrafts.documents[from];
  const attachments = composerDrafts.attachments[from];
  composerDrafts.values = moveDraft(composerDrafts.values, from, to);
  if (document) composerDrafts.documents[to] = document;
  delete composerDrafts.documents[from];
  if (attachments) composerDrafts.attachments[to] = attachments;
  delete composerDrafts.attachments[from];
  loaded.add(to);
  persist(to);
  persist(from);
  storage.flush();
  for (const move of moves) move(from, to);
}

/** A draft may take a new key while its files are on their way; the result ends the watch. */
export function followDraft(task: string, moved?: (to: string) => void): () => string {
  let key = task;
  const move = (from: string, to: string): void => {
    if (from !== key) return;
    key = to;
    moved?.(to);
  };
  moves.add(move);
  return () => {
    moves.delete(move);
    return key;
  };
}

/** Puts text into a task's draft from outside the editor, below what is already there. */
export function addComposerText(
  text: string,
  task = composerDrafts.task,
): "written" | "added below their text" {
  restore(task);
  const saved = composerDrafts.documents[task];
  writeComposerDraft(
    saved ? `${saved.text}\n\n${text}` : text,
    saved?.mentions,
    task,
    saved && joinDocs(saved, { text, mentions: [] }),
  );
  composerDrafts.insertion++;
  return saved ? "added below their text" : "written";
}

/** Unsent text follows a chat into the draft now on screen. Attachments are files of the old place and stay. */
export function carryComposerText(from: string, to = composerDrafts.task): void {
  restore(from);
  const moved = composerDrafts.documents[from];
  if (from === to || !moved) return;
  addComposerText(moved.text, to);
  writeComposerDraft("", [], from);
}

export function clearComposerDraft(task: string): void {
  composerDrafts.values = updateDraft(composerDrafts.values, task, "");
  delete composerDrafts.documents[task];
  delete composerDrafts.attachments[task];
  persist(task);
  storage.flush();
  transient.delete(task);
}
