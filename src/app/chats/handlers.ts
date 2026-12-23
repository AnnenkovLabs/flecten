import { z } from "zod";
import { CodeSchema, LedCommandSchema, LedNewsSchema } from "../../../shared/chats";
import { MoveIdSchema } from "../../../shared/moves";
import { makesSandbox } from "../../computers/led-wire";
import { SANDBOX_WAIT_MS } from "../../sandbox/setup";
import type { Handler } from "../server-session-handlers";
import type { AppService } from "../service-types";

/** Shorter than every hop above it, so the runtime answers first. */
const COMMAND_MS = 10 * 60_000;

export const LED_COMMANDS = [
  "chats.led",
  "chats.led.heard",
  "chats.led.news",
  "chats.wake",
  "code.land",
  "code.pack",
] as const;
export type LedCommandType = (typeof LED_COMMANDS)[number];

const Id = z.string().min(1).max(200);
const Heard = z.object({ leader: Id, chats: LedNewsSchema.shape.chats });
const Wake = z.object({ sessionId: Id, prompt: z.string().min(1), id: Id });
const Land = z.object({ code: CodeSchema, chat: Id, title: z.string().max(200) });
const Pack = z.object({ id: MoveIdSchema, chat: Id, leader: Id });

/** The runtime side of chats led across computers; the daemons carry these commands. */
export function ledHandlers(app: AppService): Record<LedCommandType, Handler> {
  const chats = () => {
    if (!app.chats) throw new Error("Chats are unavailable in this folder.");
    return app.chats;
  };
  const signal = (command: Record<string, unknown>) =>
    AbortSignal.timeout(makesSandbox(command) ? SANDBOX_WAIT_MS : COMMAND_MS);
  return {
    "chats.led": async (command) => ({
      result: await chats().led(LedCommandSchema.parse(command), signal(command)),
    }),
    "chats.led.news": async (command) => ({
      news: await chats().news(z.object({ leader: Id }).parse(command).leader),
    }),
    "chats.led.heard": async (command) => {
      const { leader, chats: heard } = Heard.parse(command);
      await chats().heard(leader, heard);
      return {};
    },
    "chats.wake": async (command) => {
      const { sessionId, prompt, id } = Wake.parse(command);
      return { accepted: await chats().wake(sessionId, prompt, id) };
    },
    "code.land": async (command) => chats().land(Land.parse(command), signal(command)),
    "code.pack": async (command) => {
      const { id, chat, leader } = Pack.parse(command);
      return { packed: await chats().pack(leader, chat, id, signal(command)) };
    },
  };
}
