import type { HistoryAttachment } from "../../../../shared/message-branches";
import type { FileKind } from "../types";
import type { ContextKind, ContextReference } from "./context-types";

export type SendMode = "queue" | "steer";

export type MentionKind = "file" | "folder" | "image" | ContextKind;

export interface MentionItem {
  path: string;
  kind: MentionKind;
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

export type AttachmentKind = HistoryAttachment["kind"];

export interface Attachment extends HistoryAttachment {
  path?: string;
  previewUrl?: string;
}
