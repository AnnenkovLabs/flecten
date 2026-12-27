import { z } from "zod";
import { PreviewKindSchema } from "../../../shared/file-preview";
import type { AgentFilePreview } from "./types";

export interface IdeDocument {
  path: string;
  text: string;
  savedText: string;
  file: AgentFilePreview | null;
  loading: boolean;
  saving: boolean;
  error: string | null;
  changedOnDisk: boolean;
  /** Incremented on reload so media viewers bust browser cache cleanly. */
  revision: number;
}

export const ideFileSchema = z.object({
  path: z.string(),
  size: z.number().nonnegative(),
  modified: z.number().nonnegative().optional(),
  text: z.string(),
  truncated: z.boolean(),
  binary: z.boolean(),
  kind: PreviewKindSchema.optional(),
  mime: z.string().optional(),
  hash: z.string().optional(),
  readOnlyReason: z.string().optional(),
});

export function parseIdeFile(value: unknown): AgentFilePreview {
  const { hash, readOnlyReason, kind, mime, modified, ...file } = ideFileSchema.parse(value);
  return {
    ...file,
    ...(modified === undefined ? {} : { modified }),
    ...(kind === undefined ? {} : { kind }),
    ...(mime === undefined ? {} : { mime }),
    ...(hash === undefined ? {} : { hash }),
    ...(readOnlyReason === undefined ? {} : { readOnlyReason }),
  };
}

export function isDirty(document: IdeDocument): boolean {
  return document.text !== document.savedText;
}

export function replaceFromDisk(document: IdeDocument, file: AgentFilePreview): void {
  const before = document.file;
  // Viewers load again on a new revision, so an unchanged file must not get one.
  const same =
    before?.hash === file.hash && before?.size === file.size && before?.modified === file.modified;
  document.file = file;
  document.text = file.text;
  document.savedText = file.text;
  document.changedOnDisk = false;
  document.error = null;
  if (!same) document.revision += 1;
}

/** Preserve an unsaved draft even when the agent replaces the same file. */
export function refreshDocument(document: IdeDocument, file: AgentFilePreview): void {
  if (isDirty(document)) {
    document.changedOnDisk = file.hash !== document.file?.hash || file.text !== document.savedText;
  } else {
    replaceFromDisk(document, file);
  }
}

/**
 * Puts a kept draft back over what the disk holds. A disk that moved on since is a conflict: the
 * document keeps the old hash, so saving refuses it. False when the draft says nothing new.
 */
export function restoreDraft(
  document: IdeDocument,
  draft: { text: string; hash: string },
): boolean {
  const disk = document.file;
  const text = disk?.text ?? "";
  if (draft.text === text) return false;
  const empty = { path: document.path, size: 0, text: "", truncated: false, binary: false };
  document.file = { ...(disk ?? empty), hash: draft.hash };
  document.changedOnDisk = disk?.hash !== draft.hash;
  document.savedText = text;
  document.text = draft.text;
  return true;
}
