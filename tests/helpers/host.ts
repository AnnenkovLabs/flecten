// `flecten-agent host` of the built agent: the daemon as a process, and its command line.
import { constants } from "node:fs";
import { copyFile, mkdir, mkdtemp, rename } from "node:fs/promises";
import { basename, join, resolve } from "node:path";
import { readDaemonRecord } from "../../shared/daemon-protocol.cjs";
import { AGENT, agentEnv, killAgents, readLines, spawnAgent } from "./agent-process";
import {
  closeSockets,
  HostClient,
  removeDirectories,
  tempDirectory,
  waitFor,
} from "./daemon-client";
import { onceFree, removeFolder } from "./remove-folder";

/** Next to `dist/`, so that a copy of the agent shares its blocks where the file system can. */
const COPIES = resolve(import.meta.dir, "../../.flecten/test-agents");
const copies: string[] = [];
const place = (from: string, to: string) => copyFile(from, to, constants.COPYFILE_FICLONE);

const programs = new Map<string, Promise<string>>();

/** A scripted runtime of `tests/helpers` as one program, like the agent that it stands for. */
function program(source: string): Promise<string> {
  let built = programs.get(source);
  if (!built) {
    built = (async () => {
      await mkdir(COPIES, { recursive: true });
      const path = join(COPIES, `${source}.exe`);
      const fresh = join(COPIES, `${source}-${process.pid}.exe`);
      const entry = join(import.meta.dir, `${source}.ts`);
      const build = Bun.spawnSync(["bun", "build", "--compile", entry, "--outfile", fresh]);
      if (!build.success) throw new Error(build.stderr.toString());
      await rename(fresh, path);
      return path;
    })();
    programs.set(source, built);
  }
  return built;
}

export interface HostOptions {
  profile?: string;
  args?: string[];
  env?: Record<string, string | undefined>;
  /** `fake-runtime` or `move-runtime` serves the workspaces in place of the agent. */
  runtime?: string;
}

/** Starts the daemon of a profile and waits until it listens. */
export async function startHost({ profile, args = [], env, runtime }: HostOptions = {}) {
  const served = profile ?? (await tempDirectory("flecten-host-profile-"));
  let agent = AGENT;
  if (runtime) {
    await mkdir(COPIES, { recursive: true });
    const folder = await mkdtemp(join(COPIES, "host-"));
    copies.push(folder);
    agent = join(folder, basename(AGENT));
    await place(AGENT, agent);
  }
  const child = spawnAgent(["host", "start", "--profile", served, ...args], {
    cwd: served,
    env: agentEnv(served, env),
    agent,
  });
  const out: string[] = [];
  const err: string[] = [];
  void readLines(child.stdout, (line) => out.push(line));
  void readLines(child.stderr, (line) => err.push(line));
  await waitFor(() => out.length > 0 || child.exitCode !== null, 30_000);
  const record = readDaemonRecord(served);
  if (!record || out.length === 0) throw new Error(`the host did not start: ${err.join("\n")}`);
  if (runtime) {
    // A daemon starts its runtimes from the path of its own program, also after an update has put
    // another file there. That file is the scripted runtime.
    const running = agent;
    await onceFree(() => rename(running, `${running}.old`));
    await place(await program(runtime), agent);
  }
  return {
    child,
    record,
    profile: served,
    out,
    err,
    client: new HostClient(record),
    /** Stops the daemon as a service manager does, and returns its exit code. */
    stop(): Promise<number> {
      child.kill("SIGTERM");
      return child.exited;
    },
  };
}
export type Host = Awaited<ReturnType<typeof startHost>>;

/** Runs `flecten-agent host <argv>` for a profile. */
export async function hostCli(profile: string, cwd: string, ...argv: string[]) {
  const child = spawnAgent(["host", ...argv], {
    cwd,
    env: agentEnv(profile, { FLECTEN_PROFILE: profile }),
  });
  const [out, err, code] = await Promise.all([
    new Response(child.stdout).text(),
    new Response(child.stderr).text(),
    child.exited,
  ]);
  return { code, out, err };
}

export async function cleanupHosts(): Promise<void> {
  closeSockets();
  await killAgents();
  await Promise.all(copies.splice(0).map(removeFolder));
  await removeDirectories();
}
