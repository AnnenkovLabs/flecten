import { z } from "zod";
import type { TabId } from "../types";

export type SubagentTab = `subagent:${string}`;
export type ModuleTab = `module:${string}:${string}`;
/** Things of the project a person opens as a tab of their own, any number at once. */
export type ItemKind = "file" | "chat" | "atlas" | "terminal";
export type ItemTab = `${ItemKind}:${string}`;
export type DockSurfaceId = "chats" | TabId | SubagentTab | ModuleTab | ItemTab;
export type WorkspaceSurface = "thread" | DockSurfaceId;

const ITEM_KINDS = ["file", "chat", "atlas", "terminal"] as const satisfies readonly ItemKind[];
const standardTabSchema = z.enum(["changes", "git", "pull", "history", "terminal", "browser"]);

export function isStandardTab(surface: WorkspaceSurface): surface is TabId {
  return standardTabSchema.safeParse(surface).success;
}

export function isDockSurface(surface: WorkspaceSurface): surface is DockSurfaceId {
  return surface !== "thread";
}

/** The kind and key of an item tab; nothing for every other surface. */
export function parseItem(surface: string): { kind: ItemKind; key: string } | undefined {
  const split = surface.indexOf(":");
  if (split < 0) return undefined;
  const kind = ITEM_KINDS.find((entry) => entry === surface.slice(0, split));
  const key = surface.slice(split + 1);
  return kind && key ? { kind, key } : undefined;
}

export function isItemTab(surface: string): surface is ItemTab {
  return parseItem(surface) !== undefined;
}

/** One terminal beside the conversation; `terminal` alone is the page that lists them all. */
export function isTerminalTab(surface: string): boolean {
  return parseItem(surface)?.kind === "terminal";
}

/** Atlas spaces have fixed names without a slash, so the first one ends the space. */
export function atlasTab(space: string, path: string): ItemTab {
  return `atlas:${space}/${path}`;
}

export function parseAtlasKey(key: string): { space: string; path: string } {
  const split = key.indexOf("/");
  return { space: key.slice(0, split), path: key.slice(split + 1) };
}

/** What outlives a restart: a shell does not, and subagents and modules belong to one chat. */
export const storedTabSchema = z.union([
  standardTabSchema,
  z.custom<ItemTab>(
    (value) => typeof value === "string" && isItemTab(value) && !value.startsWith("terminal:"),
  ),
]);

export function isStoredTab(surface: DockSurfaceId): boolean {
  return storedTabSchema.safeParse(surface).success;
}
