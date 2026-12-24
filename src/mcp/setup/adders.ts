import { basename } from "node:path";
import type { McpDraft } from "../../../shared/mcp";
import { configDrafts, parseJson } from "./config-json";
import { type DraftContext, serverDraft } from "./source";

/** Options of the `mcp add` commands that take a value. */
const VALUE_OPTIONS = new Set([
  ..."-s --scope -t --transport -e --env -H --header --url --bearer-token-env-var".split(" "),
  ..."--client-id --callback-port --timeout --description --include-tools --exclude-tools".split(
    " ",
  ),
]);
const FLAGS = new Set(["--client-secret", "--trust"]);

export const isHttpUrl = (value: string): boolean =>
  value.startsWith("http://") || value.startsWith("https://");

interface AddLine {
  positionals: string[];
  env: Record<string, string>;
  headers: Record<string, string>;
  transport?: string;
  url?: string;
  bearer?: string;
}

function readAdd(words: string[]): AddLine | undefined {
  const line: AddLine = { positionals: [], env: {}, headers: {} };
  let literal = false;
  for (let index = 0; index < words.length; index += 1) {
    const word = words[index] ?? "";
    // After the program of a local server every word is its own argument.
    const options = line.positionals.length < 2 || isHttpUrl(line.positionals[1] ?? "");
    if (literal || !options || !word.startsWith("-")) {
      line.positionals.push(word);
      continue;
    }
    if (word === "--") {
      literal = true;
      continue;
    }
    const equals = word.startsWith("--") ? word.indexOf("=") : -1;
    const flag = equals < 0 ? word : word.slice(0, equals);
    if (FLAGS.has(flag)) continue;
    if (!VALUE_OPTIONS.has(flag)) return undefined;
    if (equals < 0) index += 1;
    const value = equals < 0 ? words[index] : word.slice(equals + 1);
    if (value === undefined) return undefined;
    if (flag === "-e" || flag === "--env") {
      const [key = "", ...rest] = value.split("=");
      line.env[key] = rest.join("=");
    } else if (flag === "-H" || flag === "--header") {
      const [key = "", ...rest] = value.split(":");
      line.headers[key.trim()] = rest.join(":").trim();
    } else if (flag === "-t" || flag === "--transport") line.transport = value;
    else if (flag === "--url") line.url = value;
    else if (flag === "--bearer-token-env-var") line.bearer = value;
  }
  return line;
}

/** Drafts of a command that adds a server elsewhere, or undefined for any other command. */
export function adderDrafts(words: string[], context: DraftContext): McpDraft[] | undefined {
  const [first = "", second, third, ...rest] = words;
  const program = basename(first);
  if ((program === "code" || program === "code-insiders") && second === "--add-mcp")
    return configDrafts(parseJson(third ?? ""), context);
  if (!["claude", "codex", "gemini"].includes(program) || second !== "mcp") return undefined;
  if (program === "claude" && third === "add-json") {
    const line = readAdd(rest);
    const [name, json] = line?.positionals ?? [];
    const config = parseJson(json ?? "");
    return config ? configDrafts({ ...config, name }, context) : [];
  }
  if (third !== "add") return undefined;
  const line = readAdd(rest);
  if (!line) return [];
  const [name, ...target] = line.positionals;
  const url = line.url ?? target[0];
  const remote =
    line.url !== undefined ||
    (line.transport === undefined ? isHttpUrl(url ?? "") : line.transport !== "stdio");
  if (line.bearer) line.headers.Authorization = `Bearer \${${line.bearer}}`;
  const draft = serverDraft(
    remote
      ? { name, url, headers: line.headers }
      : { name, command: target[0], args: target.slice(1), env: line.env },
    context,
  );
  return draft ? [draft] : [];
}
