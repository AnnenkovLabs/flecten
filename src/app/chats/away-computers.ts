import type { ChatResult, ChatsArgs } from "../../../shared/chats";
import { type LedComputer, LedComputersSchema } from "../../computers/led-wire";
import type { ToolResult } from "../../core/types";
import { repositoryOf } from "../../git/origin";
import { markdownValue } from "../../util/markdown";
import { askDaemon } from "./daemon";
import { connectedModels, noteFor } from "./notes";
import type { ChatDeps } from "./start";

export const fail = (error: string): ToolResult => ({ ok: false, output: "", error });

export function awayDone(
  output: string,
  chat: { id: string; title: string; model?: string | undefined; cwd: string },
  computer: { id: string; name: string },
): ToolResult {
  const data: ChatResult = {
    kind: "chat",
    sessionId: chat.id,
    title: chat.title,
    ...(chat.model ? { model: chat.model } : {}),
    computer,
    cwd: chat.cwd,
  };
  return { ok: true, output, data };
}

export async function listComputers(cwd: string, signal: AbortSignal) {
  const request = { op: "computers" as const, leaderCwd: cwd };
  const [listed, repository] = await Promise.all([askDaemon(request, signal), repositoryOf(cwd)]);
  return { ...LedComputersSchema.parse(listed), repository };
}

/** The computer a person or a model names, by name or id. */
export function findComputer(computers: readonly LedComputer[], wanted: string): LedComputer {
  const named = wanted.toLowerCase();
  const byId = computers.find((computer) => computer.id === wanted);
  const found = byId
    ? [byId]
    : computers.filter((computer) => computer.name.toLowerCase() === named);
  const [first, second] = found;
  if (first && !second) return first;
  const names = computers.map((computer) => `${computer.name} (id: ${computer.id})`).join(", ");
  if (first) throw new Error(`Several computers are named ${wanted}. Use the id: ${names}.`);
  throw new Error(
    `There is no computer ${wanted}. ${names ? `Added: ${names}.` : "No other computers are added."}`,
  );
}

/** The folder of this project there: the same repository, or the one an earlier start made. */
export function folderThere(computer: LedComputer, repository: string | null) {
  const same = repository
    ? computer.projects.filter((project) => project.repository === repository)
    : [];
  return (
    same.find((project) => project.trusted) ??
    same[0] ??
    (computer.made
      ? (computer.projects.find((project) => project.path === computer.made) ?? {
          path: computer.made,
          repository: null,
          trusted: true,
        })
      : undefined)
  );
}

export async function computersResult(deps: ChatDeps, signal: AbortSignal): Promise<ToolResult> {
  const { self, computers, repository } = await listComputers(deps.cwd, signal);
  const count = (value: number | null) => (value === null ? "unknown" : String(value));
  const lines = [
    `- this computer (${markdownValue(self.name)}): online, cores free: ${count(self.freeCores)}, agents at work: ${self.running}, this project: ${deps.cwd}, models: ${connectedModels(deps.config()).length}`,
    ...computers.map((computer) => {
      const there = folderThere(computer, repository);
      const project = there
        ? `${there.path}${there.trusted ? "" : " (not trusted there)"}`
        : "not there";
      return [
        `- ${markdownValue(computer.name)} (id: ${computer.id}): ${computer.online ? "online" : "offline"}`,
        ...(computer.online
          ? [
              `cores free: ${count(computer.freeCores)}`,
              `agents at work: ${count(computer.running)}`,
            ]
          : []),
        `this project: ${project}`,
        `models: ${computer.models?.length ?? "unknown"}`,
        ...(computer.online && !computer.able ? ["its Flecten is too old to lead chats"] : []),
      ].join(", ");
    }),
  ];
  return { ok: true, output: [`# Computers (${lines.length})`, ...lines].join("\n") };
}

export function modelsThere(computer: LedComputer, args: ChatsArgs): ToolResult {
  if (!computer.models) return fail(`${computer.name} has not told its models yet.`);
  const needle = args.query?.toLowerCase();
  const found = computer.models.flatMap((address) => {
    const note = noteFor(address.slice(address.indexOf("/") + 1), undefined)?.name;
    if (needle && !`${address} ${note ?? ""}`.toLowerCase().includes(needle)) return [];
    return [`- model: ${address}${note ? `, notes: ${note}` : ""}`];
  });
  return {
    ok: true,
    output: [`# Models on ${computer.name} (${found.length})`, ...found.slice(0, 60)].join("\n"),
  };
}
