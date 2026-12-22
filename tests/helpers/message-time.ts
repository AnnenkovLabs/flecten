import type { Message } from "../../src/core/types";

const NOTE = "\n\nMessage time: ";
const STAMP = "\n\n[time: ";

/** What the user or the tool said, without the time the runtime adds for the model. */
export function untimedText(content: string): string {
  for (const marker of [NOTE, STAMP]) {
    const start = content.lastIndexOf(marker);
    if (start >= 0) return content.slice(0, start);
  }
  return content;
}

export function untimed(messages: readonly Message[] = []): Message[] {
  return messages.map((message) => {
    const copy = { ...message, content: untimedText(message.content) };
    if (copy.role === "user") {
      delete copy.sentAt;
      delete copy.effort;
    }
    return copy;
  });
}
