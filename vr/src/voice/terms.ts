import { parser } from "@lezer/javascript";
import { z } from "zod";
import { baseName } from "../client/labels";
import type { VrAgent } from "../client/types";

const Files = z.object({ files: z.array(z.string()) });
const Dictionary = z.object({
  dictionary: z.object({ entries: z.array(z.looseObject({ term: z.string() })) }),
});
const NAMES = new Set([
  "VariableDefinition",
  "PropertyDefinition",
  "TypeDefinition",
  "PropertyName",
  "VariableName",
  "TypeName",
]);
const LIMIT = 120;

/** Names declared or used in the changed lines. */
function symbols(code: string, into: Set<string>): void {
  const cursor = parser.configure({ dialect: "ts" }).parse(code).cursor();
  do {
    if (NAMES.has(cursor.name) && cursor.to - cursor.from > 3)
      into.add(code.slice(cursor.from, cursor.to));
  } while (cursor.next());
}

/** Words the recogniser should expect: changed symbols and files, the dictionary, then project files. */
export function createTerms(agent: VrAgent): { refresh(): Promise<void>; list(): string[] } {
  let files: string[] = [];
  let dictionary: string[] = [];
  return {
    async refresh() {
      const [listed, known] = await Promise.allSettled([
        agent.command("files.list"),
        agent.command("dictionary.list"),
      ]);
      if (listed.status === "fulfilled")
        files = (Files.safeParse(listed.value).data?.files ?? []).map(baseName);
      if (known.status === "fulfilled")
        dictionary =
          Dictionary.safeParse(known.value).data?.dictionary.entries.map((one) => one.term) ?? [];
    },
    list() {
      const terms = new Set<string>();
      for (const change of agent.changes()) {
        terms.add(baseName(change.path));
        symbols(
          change.hunks.flatMap((hunk) => hunk.lines.map((line) => line.text)).join("\n"),
          terms,
        );
      }
      for (const one of [...dictionary, ...files]) terms.add(one);
      return [...terms].slice(0, LIMIT);
    },
  };
}
