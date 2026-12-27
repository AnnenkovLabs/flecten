import type { HistoryAttachment } from "../../../../shared/message-branches";
import type { FileKind } from "../types";
import type { ContextKind, ContextReference } from "./context-types";

export type SendMode = "queue" | "steer";

export type MentionKind = "file" | "folder" | "image" | "line" | ContextKind;

export interface MentionItem {
  path: string;
  kind: MentionKind;
  line?: import("../../../../shared/lines").LinesLine;
  fileKind?: FileKind;
  preview?: string;
  label?: string;
  context?: ContextReference;
  resource?: { server: string; uri: string };
}

export type CommandItem = {
  name: string;
  description: string;
  hint?: string | undefined;
} & ({ source: "builtin"; aliases: readonly string[] } | { source: "command" | "skill" });

export interface SkillCommand {
  source?: "command" | "skill";
  hint?: string;
  name: string;
  description?: string;
}

export type QueueItemState = "pending" | "sending";

export interface QueuedMessage {
  id: string;
  text: string;
  mode: SendMode;
  state: QueueItemState;
  attachments?: string[];
  contexts?: ContextReference[];
}

/** Saves the new words of a waiting message. `null` holds it back and answers with what lets it go. */
export type EditQueued = (id: string, text: string | null) => unknown;

export type AttachmentKind = HistoryAttachment["kind"];

export interface Attachment extends HistoryAttachment {
  path?: string;
  previewUrl?: string;
  /** Still being read or sent to the chat's computer. */
  pending?: boolean;
}
