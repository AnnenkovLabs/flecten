/** `agent` is another chat writing here: neither it nor `twin` is the person. */
export type MessageActor = "user" | "twin" | "agent";

export function isOwnWords(actor: MessageActor | undefined): boolean {
  return actor === undefined || actor === "user";
}

/** Renderer metadata for one immutable user-message family. */
export interface MessageVersions {
  messageId: string;
  variantId: string;
  variants: string[];
  index: number;
  count: number;
}

/** Image attached to a user message, either inline as a photo tag or trailing. */
export interface MessageImage {
  /** Durable SHA-256 attachment ID in session storage when persisted. */
  attachmentId?: string;
  /** Original local file path (for optimistic local sends and fallback loading). */
  path?: string;
  /** Short visible tag label such as "Image 1" or filename. */
  label: string;
  /** Original filename for metadata display and download naming. */
  name?: string;
  mediaType?: string;
  bytes?: number;
  /** Bound source anchor inside UserMessageItem.text when embedded inline as @path. */
  inline?: {
    start: number;
    path: string;
    label?: string;
    adjacent?: string;
  };
}

export interface UserMessageItem {
  origin?: import("../../../shared/lines").LinesMessageOrigin;
  kind: "message";
  id: string;
  text: string;
  actor?: MessageActor;
  /** With `actor: "agent"`: the chat that wrote it. */
  orchestrator?: string;
  at?: string;
  queueId?: string;
  pendingDelivery?: boolean;
  /** The Lines journal entry of a message to a line; its reaction is found by it. */
  messageId?: string;
  versions?: MessageVersions;
  images?: MessageImage[];
}

export interface AnswerThreadItem {
  lineCard?: import("./lines/chat").LineCard;
  kind: "answer";
  id: string;
  text: string;
  at?: string;
  streaming?: boolean;
  summaryHtml?: string;
  summaryVariant?: "summary" | "status";
  summaryComplete?: boolean;
  complete?: boolean;
}

/** A separate composer draft keeps an unsent follow-up safe while revising history. */
export interface ComposerEdit {
  key: string;
  messageId: string;
}
