import type { AccessMode, ActiveAccessMode } from "../../../shared/access-mode";
import type { Difficulty } from "../../../shared/difficulty";
import type { ReasoningEffort } from "../../../shared/reasoning-effort";
import type { Agent } from "../contracts";
import type { FileChange } from "./changes";

export interface Project {
  path: string;
  name: string;
  projectless: boolean;
}

export type Wire = { type: string } & Record<string, unknown>;

/** One open workspace stream. */
export interface Link {
  /** A command still waiting for the connection when `signal` aborts is never sent. */
  send(command: Record<string, unknown>, signal?: AbortSignal): void;
  /** Same-origin URL of an image attached to a chat. */
  picture(sessionId: string, attachmentId: string): string;
  close(): void;
}

export interface LinkHandlers {
  message(message: Wire): void;
  state(state: "connecting" | "online" | "offline" | "unpaired"): void;
  /** The stream could not resume: state must be read again. */
  gap(): void;
}

/** The daemon as the headset sees it. The test page swaps in a scripted one. */
export interface Transport {
  paired(): Promise<boolean>;
  pair(code: string): Promise<void>;
  projects(): Promise<Project[]>;
  connect(project: Project, handlers: LinkHandlers): Promise<Link>;
}

export type Level = ReasoningEffort | "auto";

/** How the open chat works. */
export interface Setup {
  provider: string;
  /** The exact id in use, and the name a person knows it by. */
  model: string;
  modelName: string;
  level: Level;
  /** Levels this model offers; empty when there is nothing to choose. */
  levels: readonly Level[];
  difficulty: Difficulty;
  access: ActiveAccessMode;
  /** Filled share of the context window, 0 to 1. Undefined before the first request. */
  context: number | undefined;
  /** The folder the person still has to trust or not. */
  trust: string | undefined;
}

export interface ModelGroup {
  provider: string;
  name: string;
  models: ReadonlyArray<{ id: string; name: string }>;
}

export interface ChatRow {
  id: string;
  title: string;
  running: boolean;
  /** When something last happened in it. */
  updated: Date;
}

/** One message of the open chat, as it was said. */
export interface Said {
  who: "person" | "mate";
  text: string;
}

export interface VrAgent extends Agent {
  /** Undefined until the workspace has answered. A `setup` event follows every change. */
  setup(): Setup | undefined;
  /** Every enabled model, by provider. The levels of one model are one entry. */
  models(): readonly ModelGroup[];
  /** Keeps the level, or takes the nearest one the model has. */
  setModel(provider: string, id: string): Promise<void>;
  setLevel(level: Level): Promise<void>;
  setDifficulty(difficulty: Difficulty): void;
  /** For the whole project, as on the computer. */
  setAccess(mode: AccessMode): Promise<void>;
  /** False when there was nothing to compact. */
  compact(): Promise<boolean>;
  trust(accept: boolean): Promise<void>;
  /** Newest first, twenty at a time. An empty query lists all. */
  findChats(query: string, offset: number): Promise<{ chats: ChatRow[]; more: boolean }>;
  /** These act on the open chat. A copy is opened; after a deletion a new chat is. */
  rename(title: string): Promise<void>;
  copyChat(): Promise<void>;
  deleteChat(): Promise<void>;
  /** The messages of the open chat, oldest first, without tool work. */
  conversation(): Promise<readonly Said[]>;
  /** Pairs from the address if needed, opens the last project and chat. */
  start(): Promise<void>;
  pair(code: string): Promise<boolean>;
  /** Goes to the agent ahead of everything: into the running work, or in front of the next request. */
  hurry(text: string): Promise<void>;
  /** Files changed by the current request, for the notebook. */
  changes(): ReadonlyArray<FileChange>;
  /** The chat and project now open, for the door tags. */
  current(): { project: Project | undefined; chat: string };
}
