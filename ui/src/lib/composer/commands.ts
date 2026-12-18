import type { MessageKey } from "../i18n/catalogs";
import { t } from "../i18n.svelte";
import type { CommandItem, SkillCommand } from "./types";

type Builtin = Extract<CommandItem, { source: "builtin" }>;

function builtin(
  name: string,
  label: MessageKey,
  aliases: string[] = [],
  hint?: MessageKey,
): Builtin {
  return {
    source: "builtin",
    name,
    aliases,
    get description() {
      return t(label);
    },
    get hint() {
      return hint ? t(hint) : undefined;
    },
  };
}

// Aliases participate in lookup, never as additional rows. See docs/SLASH-COMMANDS.md.
export const BUILTIN_COMMANDS: readonly Builtin[] = [
  builtin("new", "Start a new chat", ["clear", "reset", "newtask", "new-chat", "newchat"]),
  builtin("model", "Switch model", ["models", "m"], "[model]"),
  builtin("compact", "Compact context", ["compress", "summarize", "summarise", "smol"], "[topic]"),
  builtin("continue", "Continue this task", [], "[clarification]"),
  builtin("find", "Search conversation", ["search"], "[query]"),
  builtin("terminal", "Open terminal", ["term", "shell", "sh"]),
  builtin("permissions", "Manage permissions", [
    "permission",
    "perms",
    "approvals",
    "allowed-tools",
  ]),
  builtin("undo", "Undo last file change"),
  builtin("redo", "Redo file change"),
  builtin("rewind", "Browse file checkpoints", [
    "checkpoints",
    "checkpoint",
    "restore",
    "rollback",
    "revert",
    "rewind-conversation",
  ]),
  builtin("export", "Save as Markdown", ["save", "export-md", "export-session"]),
];

export interface ParsedCommand {
  name: string;
  args: string;
}

function isSpace(code: number): boolean {
  return code === 32 || code === 9 || code === 10 || code === 13;
}

export function parseCommandQuery(value: string): ParsedCommand {
  const start = value.startsWith("/") ? 1 : 0;
  let end = start;

  while (end < value.length && !isSpace(value.charCodeAt(end))) end += 1;

  let argsStart = end;
  while (argsStart < value.length && isSpace(value.charCodeAt(argsStart))) argsStart += 1;

  return { name: value.slice(start, end), args: value.slice(argsStart) };
}

/** Canonical names are reserved, except for the overridable /continue prompt.
 * Project commands take precedence over skills, and both precede hidden aliases. */
function catalog(entries: readonly SkillCommand[]) {
  const named = new Map<string, CommandItem>(BUILTIN_COMMANDS.map((item) => [item.name, item]));
  for (const entry of entries) {
    const name = entry.name.toLowerCase();
    const source = entry.source ?? "skill";
    const current = named.get(name);
    if (current && (source === "skill" || (current.source === "builtin" && name !== "continue")))
      continue;
    named.set(name, {
      ...entry,
      source,
      description: entry.description ?? (source === "skill" ? t("Project skill") : t("Commands")),
    });
  }
  const lookup = new Map(named);
  for (const item of BUILTIN_COMMANDS) {
    for (const alias of item.aliases) {
      if (!lookup.has(alias)) lookup.set(alias, item);
    }
  }
  return { named, lookup };
}

/** Submit buttons, restored drafts and modified Enter never execute partial matches. */
export function resolveCommand(
  text: string,
  entries: readonly SkillCommand[] = [],
  selected?: CommandItem,
) {
  if (!text.startsWith("/") || text.includes("\n")) return;
  const { name, args } = parseCommandQuery(text);
  const command = selected ?? catalog(entries).lookup.get(name.toLowerCase());
  if (!command) return;
  // Complete the name only. Preserve all spacing and arguments in the submitted prompt.
  const prompt = name === command.name ? text : `/${command.name}${text.slice(name.length + 1)}`;
  return { command, args, prompt };
}

export function filterCommands(
  query: string,
  entries: readonly SkillCommand[] = [],
  limitPerGroup = 12,
): CommandItem[] {
  const { name, args } = parseCommandQuery(query);
  const needle = name.toLowerCase();
  const { named, lookup } = catalog(entries);
  const exact = lookup.get(needle);
  if (limitPerGroup <= 0) return [];
  if (exact && args) return [exact];

  const matches = new Set<CommandItem>();
  if (exact) matches.add(exact);
  for (const [key, item] of lookup) {
    if (key.startsWith(needle)) matches.add(item);
  }
  if (!exact && needle) {
    for (const [key, item] of named) {
      if (key.includes(needle) || item.description.toLowerCase().includes(needle))
        matches.add(item);
    }
  }
  const groups = new Map<CommandItem["source"], CommandItem[]>();
  for (const item of matches) {
    const group = groups.get(item.source) ?? [];
    if (group.length < limitPerGroup) group.push(item);
    groups.set(item.source, group);
  }
  return [...groups.values()].flat();
}
