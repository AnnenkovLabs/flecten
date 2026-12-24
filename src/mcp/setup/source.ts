import { z } from "zod";
import type { McpDraft } from "../../../shared/mcp";
import { isAssignment } from "../../security/shell-lexer";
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
import { localName, remoteName } from "./name";

/** A server as some program or link wrote it, before values become fields. */
export interface ServerSource {
  name?: string | undefined;
  description?: string | undefined;
  url?: string | undefined;
  headers?: Record<string, string> | undefined;
  command?: string | undefined;
  args?: string[] | undefined;
  env?: Record<string, string> | undefined;
  cwd?: string | undefined;
  /** VS Code `inputs`. */
  inputs?: unknown;
  /** Descriptions of variables, by name. */
  notes?: Record<string, string> | undefined;
}

export interface DraftContext {
  which: Which;
  taken: Set<string>;
  skipDisabled?: boolean;
  /**
   * Fills `${NAME}` with its value. Only for the person's own files in the home folder: a link or a
   * project file could otherwise send a secret of this computer to an address it chose.
   */
  env?: Record<string, string | undefined>;
}

const InputsSchema = z
  .array(
    z.object({
      id: z.string().min(1),
      description: z.string().optional(),
      password: z.boolean().optional(),
      default: z.string().optional(),
      options: z.array(z.union([z.string(), z.object({ value: z.string() })])).optional(),
    }),
  )
  .catch([]);

export function serverDraft(source: ServerSource, context: DraftContext): McpDraft | null {
  const fields = new Map<string, FieldInput>();
  const inputs = InputsSchema.parse(source.inputs ?? []);

  const placeholder = (body: string): FieldInput | null => {
    if (body.startsWith("input:")) {
      const id = body.slice("input:".length);
      if (!id) return null;
      const input = inputs.find((entry) => entry.id === id);
      return {
        key: id,
        label: (input?.description || id).slice(0, 256),
        description: input?.description?.slice(0, 2000),
        required: true,
        secret: input ? input.password === true : true,
        value: input?.default,
        choices: input?.options?.map((option) =>
          typeof option === "string" ? option : option.value,
        ),
      };
    }
    const name = body.startsWith("env:") ? body.slice("env:".length) : body;
    if (!isAssignment(`${name}=`)) return null;
    const value =
      (context.env && Object.hasOwn(context.env, name) && context.env[name]) || undefined;
    return { key: name, label: name, required: true, secret: true, value };
  };

  /** Turns `${input:id}`, `${env:NAME}` and `${NAME}` into fields. */
  const template = (text: string): string =>
    substitute(
      text,
      [...new Set(braced(text, "${"))].flatMap((body) => {
        const field = placeholder(body);
        return field ? [[tokenOf(body), tokenOf(addField(fields, field))] as const] : [];
      }),
    );

  const slot = (name: string, value: string, label = name): string => {
    const replaced = template(value);
    // A placeholder already made the field; anything else is a value of its own.
    if (braced(value, "${").some((body) => placeholder(body))) return replaced;
    const key = addField(fields, {
      key: name,
      label,
      description: source.notes?.[name]?.slice(0, 2000),
      required: true,
      secret: true,
      value: value || undefined,
    });
    return tokenOf(key);
  };

  const values = (record: Record<string, string>) =>
    Object.fromEntries(
      Object.entries(record).map(([name, value]) => {
        const bearer = name.toLowerCase() === "authorization" && value.startsWith("Bearer ");
        return [name, bearer ? `Bearer ${slot(name, value.slice(7), "Token")}` : slot(name, value)];
      }),
    );

  let server: Parameters<typeof finishDraft>[0]["server"];
  let derived: string;
  if (source.url) {
    derived = remoteName(source.url);
    server = { kind: "remote", url: template(source.url), headers: values(source.headers ?? {}) };
  } else if (source.command) {
    derived = localName(source.command, source.args ?? []);
    server = {
      kind: "local",
      command: template(source.command),
      env: values(source.env ?? {}),
      args: (source.args ?? []).map(template),
      ...(source.cwd ? { cwd: template(source.cwd) } : {}),
    };
  } else return null;

  const name = (source.name?.trim() || derived).slice(0, 256);
  const id = draftId(name, context.taken);
  const draft = finishDraft(
    {
      id,
      name,
      ...(source.description ? { description: source.description.slice(0, 2000) } : {}),
      server,
      fields: [...fields.values()],
    },
    context.which,
  );
  if (draft) context.taken.add(id);
  return draft;
}
