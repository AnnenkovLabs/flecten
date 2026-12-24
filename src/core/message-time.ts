import { z } from "zod";
import changed from "../../prompts/time/date-changed.md" with { type: "text" };
import template from "../../prompts/time/message.md" with { type: "text" };
import previous from "../../prompts/time/previous.md" with { type: "text" };
import queued from "../../prompts/time/queued.md" with { type: "text" };
import dictated from "../../prompts/voice-note.md" with { type: "text" };
import vrNote from "../../prompts/vr-note.md" with { type: "text" };
import {
  durationText,
  localDate,
  localDateTime,
  localDay,
  timeZoneLabel,
} from "../util/local-time";
import type { Message } from "./types";

const MINUTE = 60_000;

export const MessageSurfaceSchema = z.literal("vr");
export const VoiceShareSchema = z.number().int().min(0).max(100);
/** Below this share of dictated text the remark would only confuse the model. */
export const VOICE_SHARE_MIN = 7;

export interface MessageTime {
  /** When the message reached the model, in epoch milliseconds. */
  sentAt: number;
  /** Text for the model. The user's own words are stored and shown without it. */
  note: string;
}

/** When the latest timed message reached the model. The history itself remembers it. */
export function lastSentAt(history: readonly Message[]): number | undefined {
  const message = history.findLast((entry) => entry.role === "user" && entry.sentAt !== undefined);
  return message?.role === "user" ? message.sentAt : undefined;
}

/**
 * Time of a message that reaches the model now. It travels with the message because the system
 * prompt stays frozen for the prompt cache, so its date can be days old.
 */
export function messageTime(
  history: readonly Message[],
  {
    writtenAt,
    limit,
    voiceShare = 0,
    surface,
  }: {
    writtenAt?: number | undefined;
    limit?: string | undefined;
    voiceShare?: number | undefined;
    surface?: "vr" | undefined;
  } = {},
): MessageTime {
  const now = Date.now();
  const before = lastSentAt(history);
  const gap = before === undefined ? 0 : now - before;
  const waited = writtenAt === undefined ? 0 : now - writtenAt;
  const sentences = [
    template.trim().replace("{{time}}", localDateTime(now)).replace("{{zone}}", timeZoneLabel(now)),
    ...(gap >= MINUTE ? [previous.trim().replace("{{duration}}", durationText(gap))] : []),
    ...(waited >= MINUTE ? [queued.trim().replace("{{duration}}", durationText(waited))] : []),
    ...(before !== undefined && localDate(before) !== localDate(now)
      ? [changed.trim().replace("{{date}}", localDay(now))]
      : []),
  ];
  const note = sentences.join(" ");
  const voice =
    voiceShare >= VOICE_SHARE_MIN && dictated.trim().replace("{{share}}", String(voiceShare));
  const vr = surface === "vr" && vrNote.trim();
  return { sentAt: now, note: [limit, note, voice, vr].filter(Boolean).join("\n\n") };
}

/** The note follows the message and is added after translation, which it must not trigger. */
export function withTime(text: string, time: Pick<MessageTime, "note"> | undefined): string {
  return time ? `${text}\n\n${time.note}` : text;
}
