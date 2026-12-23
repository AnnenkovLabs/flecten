import type { Difficulty } from "../../../shared/difficulty";
import type { ContextMessage, ContextSummary } from "../../context";
import { mediaTokens } from "../media";
import { originalContextMessage, rememberContextMessage } from "../memory/context";
import { lastSentAt } from "../message-time";
import type { ImagePart, Message } from "../types";
import type { UserMessage } from "../types/message";

const contextMedia = new WeakMap<ContextMessage, ImagePart[]>();

export function toContextMessages(messages: Message[]): ContextMessage[] {
  return messages.map((message) => {
    if (message.role !== "user") {
      rememberContextMessage(message, message);
      return message;
    }
    const context: ContextMessage = {
      role: "user",
      content: message.content,
      ...(message.synthetic ? { synthetic: true } : {}),
      ...(message.memorySource === undefined ? {} : { sourceText: message.memorySource }),
      ...(message.contextSummary ? { contextSummary: message.contextSummary } : {}),
      ...(message.images?.length
        ? { mediaTokens: message.images.reduce((sum, part) => sum + mediaTokens(part), 0) }
        : {}),
    };
    rememberContextMessage(context, message);
    if (message.images?.length) contextMedia.set(context, message.images);
    return context;
  });
}

export function fromContextMessages(messages: readonly ContextMessage[]): Message[] {
  return messages.map((message) => {
    const original = originalContextMessage(message);
    if (original?.content === message.content) return { ...original };
    if (message.role === "user") {
      const images = contextMedia.get(message);
      return {
        role: "user",
        content: message.content,
        ...(message.contextSummary ? { contextSummary: message.contextSummary } : {}),
        ...(images ? { images } : {}),
      };
    }
    if (message.role === "tool") {
      return {
        role: "tool",
        toolCallId: message.toolCallId,
        name: message.name,
        content: message.content,
        ...(message.isError === undefined ? {} : { isError: message.isError }),
        ...(message.loadedTools ? { loadedTools: message.loadedTools } : {}),
        ...(message.loadNote ? { loadNote: message.loadNote } : {}),
      };
    }
    return {
      role: "assistant",
      content: message.content,
      reasoning: message.reasoning ?? "",
      toolCalls: (message.toolCalls ?? []).map((call) => ({
        id: call.id ?? "",
        name: call.name,
        args: call.args ?? {},
      })),
      ...(message.providerData === undefined ? {} : { providerData: message.providerData }),
    };
  });
}

/** The level in force; after compaction it becomes the request's base level. */
export function lastEffort(history: readonly Message[]): UserMessage["effort"] {
  const message = history.findLast((entry) => entry.role === "user" && entry.effort);
  return message?.role === "user" ? message.effort : undefined;
}

/** What the summary message inherits from the history it replaces. */
export function carriedMetadata(
  history: readonly Message[],
  contextSummary?: ContextSummary,
  difficulty?: Difficulty,
): Pick<UserMessage, "contextSummary" | "difficulty" | "effort" | "sentAt"> {
  const sentAt = lastSentAt(history);
  const effort = lastEffort(history);
  return {
    ...(effort ? { effort } : {}),
    ...(contextSummary ? { contextSummary } : {}),
    ...(difficulty ? { difficulty } : {}),
    ...(sentAt === undefined ? {} : { sentAt }),
  };
}
