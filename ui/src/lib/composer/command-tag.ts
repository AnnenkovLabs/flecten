import type { Node } from "@tiptap/pm/model";
import { Decoration, DecorationSet } from "@tiptap/pm/view";
import { linkMarkClass } from "../link-tags/marks";
import { parseCommandQuery, resolveCommand } from "./commands";
import type { SkillCommand } from "./types";

export const commandsKey = Symbol("commands");
export type CommandSource = () => readonly SkillCommand[];

export interface CommandTag {
  /** Length of the command with its slash. */
  length: number;
  class: string;
}

/** The known command or skill a message starts with. */
export function commandTag(text: string, commands: readonly SkillCommand[]): CommandTag | null {
  const found = resolveCommand(text, commands);
  if (!found) return null;
  const mark = found.command.source === "skill" ? "package" : "command";
  return {
    length: parseCommandQuery(text).name.length + 1,
    class: `context-chip is-command ${linkMarkClass(mark)}`,
  };
}

/** The command stays plain text in the document and only looks like a tag while it is one. */
export function decorateCommand(doc: Node, commands: readonly SkillCommand[]): DecorationSet {
  const first = doc.firstChild;
  if (doc.childCount !== 1 || first?.type.name !== "paragraph") return DecorationSet.empty;
  const tag = commandTag(first.textBetween(0, first.content.size, "\n", "\ufffc"), commands);
  if (!tag) return DecorationSet.empty;
  return DecorationSet.create(doc, [
    Decoration.inline(1, 1 + tag.length, { class: tag.class, spellcheck: "false" }),
  ]);
}
