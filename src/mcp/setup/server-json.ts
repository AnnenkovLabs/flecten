import { z } from "zod";
import type { McpDraft } from "../../../shared/mcp";
import { siteIcon } from "../icon";
import {
  addField,
  braced,
  draftId,
  type FieldInput,
  finishDraft,
  substitute,
  tokenOf,
  type Which,
} from "./draft";

const InputSchema = z.object({
  description: z.string().optional(),
  isRequired: z.boolean().optional(),
  isSecret: z.boolean().optional(),
  format: z.string().optional(),
  value: z.string().optional(),
  default: z.string().optional(),
  placeholder: z.string().optional(),
  choices: z.array(z.string()).optional(),
});
const ValueSchema = InputSchema.extend({
  variables: z.record(z.string(), InputSchema).optional(),
});
const KeyValueSchema = ValueSchema.extend({ name: z.string().min(1) });
const ArgumentSchema = z.discriminatedUnion("type", [
  ValueSchema.extend({ type: z.literal("positional"), valueHint: z.string().optional() }),
  ValueSchema.extend({ type: z.literal("named"), name: z.string().min(1) }),
]);
const RemoteSchema = z.object({
  type: z.string(),
  url: z.string().optional(),
  headers: z.array(KeyValueSchema).optional(),
  variables: z.record(z.string(), InputSchema).optional(),
});
const PackageSchema = z.object({
  registryType: z.string(),
  // A leading dash would be read by the runner as one of its own options.
  identifier: z
    .string()
    .min(1)
    .refine((value) => !value.startsWith("-")),
  version: z.string().optional(),
  runtimeHint: z.string().optional(),
  transport: z.object({ type: z.string() }).optional(),
  runtimeArguments: z.array(ArgumentSchema).optional(),
  packageArguments: z.array(ArgumentSchema).optional(),
  environmentVariables: z.array(KeyValueSchema).optional(),
});
const ServerSchema = z.object({
  name: z.string().min(1),
  title: z.string().optional(),
  description: z.string().optional(),
  websiteUrl: z.string().optional(),
  remotes: z.array(RemoteSchema).optional(),
  packages: z.array(PackageSchema).optional(),
  icons: z
    .array(z.object({ src: z.string().max(2048) }))
    .optional()
    .catch(undefined),
});

type Input = z.infer<typeof ValueSchema>;
type Argument = z.infer<typeof ArgumentSchema>;
type Fields = Map<string, FieldInput>;

const GITHUB = "io.github.";
const RUNNERS = new Map([
  ["npm", "npx"],
  ["pypi", "uvx"],
  ["oci", "docker"],
  ["nuget", "dnx"],
]);
const HINTS = new Set(["npx", "bunx", "uvx", "docker", "dnx"]);
const PREFIXES: Record<string, string[]> = { npx: ["-y"], docker: ["run", "-i", "--rm"] };
const FORMATS = { number: "number", boolean: "boolean", filepath: "file" } as const;

function inputField(key: string, input: z.infer<typeof InputSchema>): FieldInput {
  return {
    key: key.slice(0, 256),
    label: key.slice(0, 256),
    description: input.description?.slice(0, 2000),
    required: input.isRequired ?? false,
    secret: input.isSecret ?? false,
    format: FORMATS[input.format as keyof typeof FORMATS] ?? "string",
    value: input.default,
    placeholder: input.placeholder,
    choices: input.choices,
  };
}

const isVariable = (name: string) =>
  name.length > 0 && !['"', "'", " ", "{", ":", ","].some((char) => name.includes(char));

/** The template of an input: fixed text, text with variables, or one field of its own. */
function template(key: string, input: Input, fields: Fields): string {
  if (input.value === undefined) return tokenOf(addField(fields, inputField(key, input)));
  const names = [...new Set(braced(input.value, "{"))].filter(isVariable);
  const inherited: z.infer<typeof InputSchema> = {
    description: input.description,
    isRequired: input.isRequired,
    isSecret: input.isSecret,
  };
  return substitute(
    input.value,
    names.flatMap((name) => {
      const variable = input.variables?.[name] ?? inherited;
      const token = variable.value ?? tokenOf(addField(fields, inputField(name, variable)));
      // Some publishers write `${name}` where the format says `{name}`.
      return [
        [`\${${name}}`, token],
        [`{${name}}`, token],
      ] as const;
    }),
  );
}

function argument(entry: Argument, fields: Fields): string[] {
  if (entry.type === "positional") return [template(entry.valueHint ?? "argument", entry, fields)];
  if (entry.value === "") return [entry.name];
  let start = 0;
  while (entry.name[start] === "-") start += 1;
  return [entry.name, template(entry.name.slice(start) || "argument", entry, fields)];
}

function localServer(entry: z.infer<typeof PackageSchema>, fields: Fields) {
  const fallback = RUNNERS.get(entry.registryType) ?? "";
  const hint = entry.runtimeHint ?? "";
  const runner = HINTS.has(hint) ? hint : fallback;
  const prefix = PREFIXES[runner] ?? [];
  const env: Record<string, string> = {};
  for (const variable of entry.environmentVariables ?? [])
    env[variable.name] = template(variable.name, variable, fields);
  const runtime = (entry.runtimeArguments ?? [])
    .filter((arg) => !prefix.includes(arg.type === "named" ? arg.name : (arg.value ?? "")))
    .flatMap((arg) => argument(arg, fields));
  const own = (entry.packageArguments ?? []).flatMap((arg) => argument(arg, fields));
  const forwarded = runner === "docker" ? Object.keys(env).flatMap((name) => ["-e", name]) : [];
  const spec =
    entry.registryType === "oci" || !entry.version
      ? entry.identifier
      : `${entry.identifier}@${entry.version}`;
  const tail = runner === "dnx" ? ["--yes", ...(own.length > 0 ? ["--", ...own] : [])] : own;
  return {
    kind: "local" as const,
    command: runner,
    args: [...prefix, ...runtime, ...forwarded, spec, ...tail],
    env,
  };
}

function remoteServer(remote: z.infer<typeof RemoteSchema> & { url: string }, fields: Fields) {
  const headers: Record<string, string> = {};
  const url = template(
    "url",
    { value: remote.url, variables: remote.variables, isRequired: true },
    fields,
  );
  for (const header of remote.headers ?? [])
    headers[header.name] = template(header.name, header, fields);
  return { kind: "remote" as const, url, headers };
}

/** The draft of one `server.json` (2025-12-11). Invalid or unrunnable entries give none. */
export function registryDrafts(server: unknown, which: Which = Bun.which): McpDraft[] {
  const parsed = ServerSchema.safeParse(server);
  if (!parsed.success) return [];
  const { name, title, description, websiteUrl, remotes = [], packages = [], icons } = parsed.data;
  const slash = name.indexOf("/");
  const namespace = slash > 0 ? name.slice(0, slash) : "";
  // The registry proves who owns a name: a GitHub account or a domain written backwards.
  const picture =
    icons?.find((icon) => icon.src.startsWith("https://"))?.src ??
    (namespace.startsWith(GITHUB)
      ? `https://avatars.githubusercontent.com/${encodeURIComponent(namespace.slice(GITHUB.length))}?s=80`
      : siteIcon(`https://${namespace.split(".").reverse().join(".")}`));
  const fields: Fields = new Map();
  const remote = ["streamable-http", "sse"]
    .flatMap((type) => remotes.filter((entry) => entry.type === type))
    .find(
      (entry): entry is typeof entry & { url: string } =>
        entry.url?.startsWith("http://") === true || entry.url?.startsWith("https://") === true,
    );
  const local = packages.find(
    (entry) => RUNNERS.has(entry.registryType) && (entry.transport?.type ?? "stdio") === "stdio",
  );
  if (!remote && !local) return [];
  const shown = (title || name.slice(slash + 1) || name).slice(0, 256);
  const draft = finishDraft(
    {
      id: draftId(shown, []),
      name: shown,
      ...(description ? { description: description.slice(0, 2000) } : {}),
      ...(websiteUrl ? { website: websiteUrl.slice(0, 2048) } : {}),
      ...(slash > 0 ? { publisher: namespace.slice(0, 256) } : {}),
      ...(picture ? { iconSource: picture } : {}),
      server: remote
        ? remoteServer(remote, fields)
        : localServer(local as z.infer<typeof PackageSchema>, fields),
      fields: [...fields.values()],
    },
    which,
  );
  return draft ? [draft] : [];
}
