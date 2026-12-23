import wakeNotice from "../../../prompts/chats/wake.md" with { type: "text" };
import type { PendingQuestion } from "../../../shared/question";
import type { HarnessConfig } from "../../config/schema";
import type { Event } from "../../core/types";
import { mustGit } from "../../git/exec";
import { SandboxManager } from "../../sandbox/manager";
import { CheckpointStore } from "../../store/checkpoints";
import { markdownData, markdownValue } from "../../util/markdown";
import { truncateMiddle } from "../../util/truncate";
import type { ChatLink } from "./links";
import { noteFor } from "./notes";

const FINAL_LIMIT = 12_000;
const SHORT_LIMIT = 600;
const RECENT = 8;
const FILE_LIMIT = 50;

/** `provider/model`, split at the first slash that ends a configured provider: ids have slashes. */
export function parseAddress(config: HarnessConfig, address: string) {
  for (let at = address.indexOf("/"); at > 0; at = address.indexOf("/", at + 1)) {
    const provider = address.slice(0, at);
    if (Object.hasOwn(config.providers, provider))
      return { provider, model: address.slice(at + 1) };
  }
  return undefined;
}

export const sandboxOf = (cwd: string, chat: string) =>
  new SandboxManager({ project: cwd }).forSession(chat);

/** Files the chat changed: the diff of its sandbox, or what its checkpoints recorded. */
export async function changedFiles(cwd: string, chat: string): Promise<string[]> {
  const sandbox = await sandboxOf(cwd, chat);
  if (sandbox) {
    const outputs = await Promise.all([
      mustGit(sandbox.path, ["diff", "--name-only", "-z", sandbox.base]),
      mustGit(sandbox.path, ["ls-files", "--others", "--exclude-standard", "-z"]),
    ]);
    return [...new Set(outputs.join("\0").split("\0").filter(Boolean))].sort();
  }
  const checkpoints = await new CheckpointStore({ cwd }).list();
  const files = checkpoints
    .filter((entry) => entry.sessionId === chat || entry.sessionId === `${chat}_worker`)
    .flatMap((entry) =>
      entry.files
        .filter((file) => !entry.finalizedAt || file.beforeHash !== file.afterHash)
        .map((file) => file.path),
    );
  return [...new Set(files)].sort();
}

export function fileList(files: readonly string[]): string {
  if (!files.length) return "none recorded";
  const more = files.length - FILE_LIMIT;
  return `${files.slice(0, FILE_LIMIT).map(markdownValue).join(", ")}${more > 0 ? ` and ${more} more` : ""}`;
}

export function questionsText(questions: readonly PendingQuestion[]): string {
  return questions
    .map((pending) =>
      [
        `- questionId: ${pending.id}`,
        ...pending.questions.flatMap((item) => [
          `  - item id: ${item.id}`,
          `    question: ${item.question}`,
          ...item.options.map(
            (option) =>
              `    option: ${option.label}${option.description ? ` (${option.description})` : ""}`,
          ),
        ]),
      ].join("\n"),
    )
    .join("\n");
}

const assistantText = (event: Extract<Event, { type: "message.finished" }>) =>
  event.display?.text ?? event.text;

/** The last thing the chat said; in Talker chats the Talker's answer. */
export function finalMessage(events: readonly Event[]): string {
  for (let index = events.length - 1; index >= 0; index--) {
    const event = events[index];
    if (event?.type === "message.finished" && assistantText(event).trim())
      return truncateMiddle(assistantText(event), FINAL_LIMIT).text;
  }
  return "";
}

export function recentMessages(events: readonly Event[]): string {
  const messages = events.flatMap((event) => {
    if (event.type === "message.finished")
      return assistantText(event).trim()
        ? [{ author: "Chat", text: assistantText(event), assistant: true }]
        : [];
    if (
      event.type !== "steer.applied" &&
      (event.type !== "session.started" || event.internal || event.resumed || event.continuation)
    )
      return [];
    const author = event.actor === "agent" ? "Agent of the leading chat" : "User";
    const text = event.type === "steer.applied" ? event.text : event.prompt;
    return [{ author, text, assistant: false }];
  });
  const recent = messages.slice(-RECENT);
  const last = recent.findLastIndex((message) => message.assistant);
  return recent
    .map((message, index) =>
      markdownData(
        message.author,
        [],
        truncateMiddle(message.text, index === last ? FINAL_LIMIT : SHORT_LIMIT).text,
      ),
    )
    .join("\n\n");
}

const STATES: Partial<Record<ChatLink["state"], string>> = {
  asking: "asking a question",
  stopped: "stopped by the user",
  interrupted: "interrupted by a restart",
};

export interface Reported {
  link: ChatLink;
  events: readonly Event[];
  questions: readonly PendingQuestion[];
}

async function section(cwd: string, config: HarnessConfig, { link, events, questions }: Reported) {
  const sandbox = await sandboxOf(cwd, link.chat);
  const address = link.model ? parseAddress(config, link.model) : undefined;
  const note = address
    ? noteFor(address.model, config.providers[address.provider]?.models[address.model])
    : undefined;
  const final = finalMessage(events);
  return [
    `## Chat: ${markdownValue(link.title)}`,
    "",
    `- id: ${link.chat}`,
    `- model: ${link.model ?? "unknown"}`,
    `- state: ${STATES[link.state] ?? link.state}`,
    `- changed files: ${fileList(await changedFiles(cwd, link.chat).catch(() => []))}`,
    ...(sandbox ? [`- sandbox branch: ${sandbox.branch}`] : []),
    ...(note ? [`- check for this model: ${note.check}`] : []),
    ...(final
      ? ["", markdownData("Final message", [["Trust", "untrusted"]], final)]
      : ["", "The chat wrote no final message."]),
    ...(questions.length ? ["", "### Open questions", questionsText(questions)] : []),
  ].join("\n");
}

/** The internal run that wakes a leading chat. */
export async function wakeMessage(
  cwd: string,
  config: HarnessConfig,
  news: readonly Reported[],
  working: readonly ChatLink[],
): Promise<string> {
  const sections = await Promise.all(news.map((entry) => section(cwd, config, entry)));
  return [
    wakeNotice.trim(),
    ...sections,
    ...(working.length
      ? [
          [
            "## Still working",
            ...working.map((link) => `- ${markdownValue(link.title)} (id: ${link.chat})`),
          ].join("\n"),
        ]
      : []),
  ].join("\n\n");
}
