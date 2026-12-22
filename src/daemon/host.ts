import { z } from "zod";
import { redact } from "../util/redact";
import type { HostIo } from "./cli";
import { startDaemon } from "./daemon";
import { runtimeCommand } from "./runtime-process";
import { type OpenWorkspace, OpenWorkspaceSchema, RetentionSchema } from "./schema";
import { daemonReady } from "./wire";

/** Only launch options and folder identities cross the parent pipe. Never forward credentials or commands. */
const HostPlan = z.object({
  profile: z.string().min(1),
  owned: z.boolean(),
  service: z.boolean().optional(),
  server: z.boolean().optional(),
  port: z.number().int().min(0).max(65535).optional(),
  retain: RetentionSchema.optional(),
  workspaces: z.array(OpenWorkspaceSchema),
});
type Plan = z.infer<typeof HostPlan>;

async function serve(plan: Plan, io: HostIo, managed: boolean) {
  let restart: OpenWorkspace[] | undefined;
  const daemon = await startDaemon({
    profile: plan.profile,
    owned: plan.owned,
    service: plan.service === true,
    server: plan.server === true,
    env: io.env,
    log: (line) => io.err(`${redact(line)}\n`),
    ...(plan.port === undefined ? {} : { port: plan.port }),
    ...(plan.retain === undefined ? {} : { retain: plan.retain }),
    onRestart: (folders) => {
      restart = folders;
    },
  });
  io.atExit(daemon.releaseSync);
  for (const folder of plan.workspaces) {
    try {
      daemon.registry.open(folder);
    } catch (error) {
      io.err(`${redact(String(error))}\n`);
    }
  }
  if (!managed) io.out(`${JSON.stringify(daemonReady(daemon.record.url, plan.profile))}\n`);
  const owner = new AbortController();
  const stopped = io.stopRequested(managed || plan.owned).then(() => owner.abort());
  await Promise.race([daemon.stopped, stopped]);
  await daemon.stop();
  return { restart, owner: owner.signal };
}

/**
 * The original starter keeps its terminal or Electron stdin. Only after a requested restart
 * does it become a launcher. Each new daemon is a direct child, never a chain of launchers.
 */
export async function runHost(plan: Plan, io: HostIo): Promise<number> {
  const first = await serve(plan, io, false);
  let next = first.restart;
  const owner = first.owner;
  while (next && !owner.aborted) {
    const workspaces: OpenWorkspace[] = next;
    next = undefined;
    const child = Bun.spawn([...runtimeCommand(), "host", "serve"], {
      stdin: "pipe",
      stdout: "ignore",
      stderr: "inherit",
      env: { ...io.env, BUN_FEATURE_FLAG_NO_ORPHANS: "1" },
      windowsHide: true,
      ipc(message) {
        const parsed = HostPlan.shape.workspaces.safeParse(message);
        if (parsed.success) next = parsed.data;
      },
    });
    let watchdog: ReturnType<typeof setTimeout> | undefined;
    const stop = () => {
      void child.stdin.end();
      watchdog = setTimeout(() => child.kill("SIGKILL"), 10_000);
      watchdog.unref?.();
    };
    owner.addEventListener("abort", stop, { once: true });
    try {
      child.send({ ...plan, workspaces });
      const code = await child.exited;
      if (code !== 0) return code;
    } finally {
      clearTimeout(watchdog);
      owner.removeEventListener("abort", stop);
    }
  }
  return 0;
}

/** A new executable receives the launch plan from its starter, not from the HTTP caller. */
export async function serveChild(io: HostIo): Promise<number> {
  const input = await new Promise<unknown>((resolve, reject) => {
    const timeout = setTimeout(() => reject(new Error("missing host launch plan")), 10_000);
    process.once("message", (message) => {
      clearTimeout(timeout);
      resolve(message);
    });
  });
  const { restart, owner } = await serve(HostPlan.parse(input), io, true);
  if (restart && !owner.aborted) process.send?.(restart);
  process.disconnect?.();
  return 0;
}
