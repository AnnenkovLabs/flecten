import { isAbsolute } from "node:path";
import type { McpDraft } from "../../../shared/mcp";
import { isAssignment, parseShell } from "../../security/shell-lexer";
import { adderDrafts } from "./adders";
import { dockerRun } from "./name";
import { type DraftContext, serverDraft } from "./source";

const PROGRAMS = new Set(
  "npx bunx pnpx pnpm yarn npm node bun deno uvx uv pipx python python3 docker podman go dotnet java jbang".split(
    " ",
  ),
);

/** Drafts of one command line, or undefined when the text is not one. */
export function commandDrafts(text: string, context: DraftContext): McpDraft[] | undefined {
  const { commands, complete } = parseShell(text);
  const [line] = commands;
  if (!complete || !line || commands.length !== 1 || line.redirects.length > 0) return undefined;
  const words = line.argv.map((word) => word.value);
  const assignments = [...line.assignments];
  // Behind a copied prompt `$` the lexer no longer sees assignments as such.
  if (words[0] === "$") {
    words.shift();
    while (isAssignment(words[0] ?? "")) assignments.push(words.shift() ?? "");
  }
  const added = adderDrafts(words, context);
  if (added) return added;
  const [command, ...args] = words;
  if (!command) return undefined;
  const path =
    isAbsolute(command) || ["./", "../", "~/"].some((start) => command.startsWith(start));
  const known = args.length > 0 && (PROGRAMS.has(command) || context.which(command) !== null);
  if (!path && !known) return undefined;
  const env = Object.fromEntries(
    assignments.map((assignment) => {
      const [key = "", ...rest] = assignment.split("=");
      return [key, rest.join("=")];
    }),
  );
  if (command === "docker" || command === "podman")
    for (const name of dockerRun(args).forwarded) env[name] ??= "";
  const draft = serverDraft({ command, args, env }, context);
  return draft ? [draft] : [];
}
