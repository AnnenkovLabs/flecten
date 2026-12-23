import chatMoved from "../../prompts/chat-moved.md" with { type: "text" };
import submodules from "../../prompts/chat-moved-submodules.md" with { type: "text" };
import type { PromptSection } from "../core/prompt";
import { readMark } from "./mark";

/** What the model of a chat that came from another computer has to know. */
export async function movedSection(
  cwd: string,
  sessionId: string,
  folder: string,
): Promise<PromptSection | undefined> {
  const mark = await readMark(cwd, sessionId);
  if (mark?.state !== "arrived") return undefined;
  const values: Record<string, string> = {
    computer: mark.peer.name,
    from: mark.peer.cwd,
    folder,
  };
  const text = Object.entries(values).reduce(
    (body, [name, value]) => body.replaceAll(`{{${name}}}`, () => value),
    chatMoved.trim(),
  );
  return {
    id: "chat-moved",
    required: true,
    text: mark.submodules ? `${text}\n${submodules.trim()}` : text,
  };
}
