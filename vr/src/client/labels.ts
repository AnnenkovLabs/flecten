import { z } from "zod";
import { type MessageKey, t } from "../text";
import type { Call } from "./events";

const Args = z.looseObject({
  path: z.string().optional(),
  command: z.string().optional(),
  verification: z.boolean().optional(),
});

/** The last part of a path, on any system. */
export function baseName(path: string): string {
  const cut = Math.max(path.lastIndexOf("/"), path.lastIndexOf("\\"));
  return path.slice(cut + 1) || path;
}

const argsOf = (call: Call) => Args.safeParse(call.args).data ?? {};

/** Harness plumbing the person never sees. */
const HIDDEN = new Set([
  "worker",
  "ask_talker",
  "criterion",
  "context",
  "done",
  "ask",
  "jobs",
  "skill",
]);

const PLAIN: Record<string, MessageKey> = {
  grep: "I am searching the code",
  glob: "I am searching the code",
  lsp: "I am searching the code",
  files: "I am searching the code",
  web_search: "I am searching the web",
  web_fetch: "I am reading a web page",
  task: "I am asking a helper",
  todo: "I am planning the steps",
  memory: "I am checking the notes",
  atlas: "I am checking the notes",
  generate_image: "I am making a picture",
  apply_patch: "I am changing the code",
};

export const isCheck = (call: Call): boolean =>
  (call.name === "bash" || call.name === "terminal") && argsOf(call).verification === true;

/** One plain sentence about a tool call, and the file it is about. */
export function describe(call: Call): { label: string; file?: string } | undefined {
  if (HIDDEN.has(call.name)) return undefined;
  const { path } = argsOf(call);
  const file = path === undefined ? undefined : path;
  if (call.name === "read")
    return file
      ? { label: t("I am reading {file}", { file: baseName(file) }), file }
      : { label: t("I am reading the code") };
  if (call.name === "write" || call.name === "edit")
    return file
      ? { label: t("I am changing {file}", { file: baseName(file) }), file }
      : { label: t("I am changing the code") };
  if (call.name === "bash" || call.name === "terminal")
    return { label: t(isCheck(call) ? "I am running the tests" : "I am running a command") };
  return { label: t(PLAIN[call.name] ?? "I am working") };
}
