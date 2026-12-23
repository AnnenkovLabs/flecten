import { join } from "node:path";
import { z } from "zod";
import keepAwakeText from "../../../prompts/agent-tools/keep_awake.md" with { type: "text" };
import storageCleanup from "../../../prompts/agent-tools/storage_cleanup.md" with { type: "text" };
import storageUsage from "../../../prompts/agent-tools/storage_usage.md" with { type: "text" };
import { holdAwake } from "../../daemon/remote/awake";
import { resolveStateRoot, scratchRoot } from "../../store/paths";
import { defineTool, type Tool } from "../../tools/types";
import { confirmations, perHost } from "./confirm";
import type { AgentHost } from "./host";
import { CLEANUP, type Plan, plan, sandboxes } from "./storage/cleanup";
import { add, bytes, entries, freeBytes, measure, none, type Size } from "./storage/measure";

const talker = ["talker"] as const;
const MEASURE_MS = 20_000;
const NAMED: Record<string, string> = {
  sessions: "Chats",
  trash: "Trash",
  checkpoints: "Checkpoints",
  shadow: "Checkpoints",
  cache: "Caches",
};

async function projectRoot(host: AgentHost): Promise<string> {
  const reply = await host.command("settings.get");
  return (reply as { settings: { info: { cwd: string } } }).settings.info.cwd;
}

async function usage(host: AgentHost, signal: AbortSignal): Promise<string> {
  const project = await projectRoot(host);
  const state = resolveStateRoot(project);
  const deadline = Date.now() + MEASURE_MS;
  const sizes = new Map<string, Size>(
    ["Chats", "Trash", "Checkpoints", "Sandboxes", "Caches", "Scratch files", "Other"].map(
      (name) => [name, none()],
    ),
  );
  const count = async (name: string, path: string) =>
    add(sizes.get(name) as Size, await measure(path, signal, deadline));
  const logs = none();
  for (const id of await entries(join(state, "sessions")))
    add(logs, await measure(join(state, "sessions", id, "logs"), signal, deadline));
  for (const name of await entries(state)) await count(NAMED[name] ?? "Other", join(state, name));
  await count("Scratch files", scratchRoot(project));
  for (const box of await sandboxes(host)) await count("Sandboxes", box.path);

  const total = [...sizes.values()].reduce(add, none());
  const line = (name: string, size: Size) =>
    `- ${name}: ${bytes(size.bytes)}${size.partial ? " or more" : ""} in ${size.files} files`;
  return [
    "# Flecten storage for this project",
    ...[...sizes].map(([name, size]) => line(name, size)),
    line("Total", total),
    `Tool output logs, part of Chats: ${bytes(logs.bytes)}`,
    `Free disk space: ${bytes(await freeBytes(project))}`,
    total.partial
      ? `Measuring stopped after ${MEASURE_MS / 1000} seconds, so sizes marked "or more" are incomplete.`
      : "",
  ]
    .filter(Boolean)
    .join("\n");
}

const cleanupsOf = perHost(() => confirmations<Plan>());
const awakeOf = perHost((): { release?: (() => void) | undefined } => ({}));

export function storageTools(host: AgentHost): Tool[] {
  const cleanups = cleanupsOf(host);
  const awake = awakeOf(host);
  const key = (args: { what: string; olderThanDays: number }) =>
    `${args.what} ${args.olderThanDays}`;

  return [
    defineTool({
      name: "storage_usage",
      description: storageUsage,
      group: "storage",
      loading: "rare",
      roles: talker,
      permission: () => "read",
      timeoutMs: () => MEASURE_MS * 2,
      schema: z.object({}).strict(),
      async execute(_args, context) {
        return { ok: true, output: await usage(host, context.signal) };
      },
    }),
    defineTool({
      name: "storage_cleanup",
      description: storageCleanup,
      group: "storage",
      loading: "rare",
      roles: talker,
      mutating: true,
      permission: () => "write",
      timeoutMs: () => MEASURE_MS * 6,
      risk: (args) => {
        const planned = cleanups.name(key(args));
        return planned
          ? {
              label: "Delete stored data",
              detail: `${planned.detail} ${planned.lost} This cannot be undone.`,
            }
          : undefined;
      },
      schema: z
        .object({
          what: z.enum(CLEANUP),
          olderThanDays: z
            .number()
            .int()
            .min(0)
            .max(3650)
            .describe("Only what is at least this old; 0 takes everything of the kind."),
        })
        .strict(),
      async execute(args, context) {
        const confirmed = cleanups.take(key(args));
        if (confirmed) return { ok: true, output: await confirmed.remove(context) };
        const planned = await plan(args.what, {
          host,
          project: await projectRoot(host),
          olderThanDays: args.olderThanDays,
          context,
          deadline: Date.now() + MEASURE_MS,
        });
        if (!planned.count)
          return { ok: true, output: `Nothing to remove. Found: ${planned.detail}` };
        cleanups.offer(key(args), planned);
        return {
          ok: true,
          output: `Nothing is removed yet. This would go: ${planned.detail}\n${planned.lost} This cannot be undone.\nCall storage_cleanup again with the same arguments to remove it; the user is asked with these numbers.`,
        };
      },
    }),
    defineTool({
      name: "keep_awake",
      description: keepAwakeText,
      group: "storage",
      loading: "rare",
      roles: talker,
      permission: () => null,
      schema: z
        .object({
          minutes: z
            .number()
            .int()
            .min(0)
            .max(720)
            .describe("How long from now. 0 lets the computer sleep again."),
        })
        .strict(),
      async execute({ minutes }) {
        awake.release?.();
        awake.release = undefined;
        if (!minutes) return { ok: true, output: "The computer may sleep as usual again." };
        awake.release = await holdAwake(minutes * 60_000);
        if (!awake.release)
          return {
            ok: false,
            output: "",
            error:
              "This computer did not accept a request to stay awake. The user can change the sleep setting of the system for the time of the work.",
          };
        const until = new Date(Date.now() + minutes * 60_000);
        return {
          ok: true,
          output: `The computer stays awake for ${minutes} minutes, until ${until.toLocaleTimeString("en-GB")}. The screen may still turn off.`,
        };
      },
    }),
  ];
}
