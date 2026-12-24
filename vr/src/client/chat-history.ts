import { z } from "zod";
import { lastDifficulty } from "../../../shared/difficulty";
import { SessionEvent, Started } from "./events";
import type { Said, VrAgent } from "./types";

const Chat = z.looseObject({
  id: z.string(),
  title: z.string(),
  running: z.boolean().optional(),
  updatedAt: z.iso.datetime(),
});
const Chats = z.looseObject({ sessions: z.array(Chat) });
export const Fork = z.looseObject({ session: z.looseObject({ id: z.string() }) });
const Page = z.looseObject({
  events: z.array(z.unknown()),
  nextPage: z.string().optional(),
});

export async function listChats(
  command: VrAgent["command"],
  fields: { limit: number; offset?: number; query?: string },
) {
  const reply = Chats.safeParse(await command("sessions.list", fields));
  return (
    reply.data?.sessions.map(({ id, title, running, updatedAt }) => ({
      id,
      title,
      running: running === true,
      updated: new Date(updatedAt),
    })) ?? []
  );
}

export async function readConversation(
  command: VrAgent["command"],
  id: string,
  signal: AbortSignal,
) {
  const messages: Said[] = [];
  const starts: z.infer<typeof Started>[] = [];
  let pageToken: string | undefined;
  for (let page = 0; page < 40; page++) {
    const reply = Page.safeParse(
      await command(
        "sessions.get",
        { id, paged: true, ...(pageToken ? { pageToken } : {}) },
        signal,
      ),
    );
    if (!reply.success) break;
    for (const raw of reply.data.events) {
      const parsed = SessionEvent.safeParse(raw);
      if (!parsed.success) continue;
      const event = parsed.data;
      if (event.type === "session.started") {
        if (event.difficulty) starts.push(event);
        if (event.prompt && !event.internal && !event.continuation)
          messages.push({ who: "person", text: event.prompt });
      } else if (event.type === "worker.event") {
        const started = Started.safeParse(event.event).data;
        if (started?.difficulty) starts.push(started);
      } else if (event.type === "steer.applied") {
        messages.push({ who: "person", text: event.text });
      } else if (event.type === "message.finished" && event.toolCalls.length === 0) {
        const text = event.display?.text ?? event.text;
        if (text) messages.push({ who: "mate", text });
      }
    }
    pageToken = reply.data.nextPage;
    if (!pageToken) break;
  }
  return { messages, difficulty: starts.length ? lastDifficulty(starts) : undefined };
}
