import { afterEach, beforeEach } from "bun:test";
import { execFileSync } from "node:child_process";
import { chmod, cp, mkdir, mkdtemp, realpath, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { MoveLanded, MoveManifest } from "../../shared/moves";
import { createHandlers } from "../../src/app/server-handlers";
import { type AppService, createAppService } from "../../src/app/service";
import { movesDir } from "../../src/move/folder";

const dirs: string[] = [];
const apps: AppService[] = [];
const saved: Record<string, string | undefined> = {};
export const SESSION = "s_moving";
// The runtime keeps its own folders in the project.
export const EVERYTHING = [
  ...["status", "--porcelain", "-uall", "--", "."],
  ...[":(exclude).flecten", ":(exclude).liquid"],
];

export async function temp(name: string): Promise<string> {
  const path = await realpath(await mkdtemp(join(tmpdir(), `flecten-move-${name}-`)));
  dirs.push(path);
  return path;
}

export const git = (cwd: string, ...args: string[]) =>
  execFileSync("git", ["-c", "user.name=t", "-c", "user.email=t@t", ...args], {
    cwd,
    encoding: "utf8",
  });

/** Put back after the test. */
export const saveEnv = (name: string) => {
  saved[name] = process.env[name];
};

/** A sandbox home and config of its own for every test; everything made is removed after it. */
export function isolate(): void {
  beforeEach(async () => {
    for (const name of ["FLECTEN_SANDBOX_HOME", "FLECTEN_CONFIG", "FLECTEN_PROFILE"]) saveEnv(name);
    const home = await temp("home");
    process.env.FLECTEN_SANDBOX_HOME = home;
    process.env.FLECTEN_CONFIG = join(home, "config.json");
    await writeFile(process.env.FLECTEN_CONFIG, "{}\n");
  });

  afterEach(async () => {
    for (const app of apps.splice(0)) await app.dispose();
    for (const [name, value] of Object.entries(saved)) {
      if (value === undefined) delete process.env[name];
      else process.env[name] = value;
    }
    await Promise.all(dirs.splice(0).map((dir) => rm(dir, { recursive: true, force: true })));
  });
}

/** One computer: a project folder, its profile and the runtime that answers for it. */
export async function computer(project: string, profile?: string) {
  const home = profile ?? (await temp("profile"));
  process.env.FLECTEN_PROFILE = home;
  const app = await createAppService(project);
  apps.push(app);
  const handlers = createHandlers(app, () => undefined);
  const call = async <T = Record<string, never>>(
    type: keyof typeof handlers,
    fields: Record<string, unknown> = {},
  ): Promise<T> => {
    process.env.FLECTEN_PROFILE = home;
    return (await handlers[type]({ type, ...fields })) as T;
  };
  return { project, profile: home, app, call };
}
type Computer = Awaited<ReturnType<typeof computer>>;

export async function chat(project: string): Promise<string> {
  const folder = join(project, ".flecten", "sessions", SESSION);
  await mkdir(join(folder, "attachments"), { recursive: true });
  const events = [
    {
      type: "session.started",
      sessionId: SESSION,
      prompt: "Fix the parser",
      provider: "p",
      model: "m",
    },
    {
      type: "session.finished",
      sessionId: SESSION,
      result: {
        sessionId: SESSION,
        pass: false,
        stopReason: "end",
        summary: "",
        turns: 1,
        usage: { input: 0, output: 0, cached: 0 },
      },
    },
  ];
  await writeFile(
    join(folder, "events.jsonl"),
    events
      .map((event, seq) =>
        JSON.stringify({
          seq: seq + 1,
          ts: new Date().toISOString(),
          schemaVersion: 1,
          sessionId: SESSION,
          event,
        }),
      )
      .join("\n")
      .concat("\n"),
  );
  await writeFile(join(folder, "attachments", "a.bin"), new Uint8Array([0, 1, 2, 255]));
  await writeFile(
    join(folder, "queue.json"),
    JSON.stringify({
      version: 1,
      items: [{ id: "q1", text: "then test", mode: "queue", createdAt: 1, state: "pending" }],
    }),
  );
  return folder;
}

let moves = 0;
export const moveId = () => {
  moves += 1;
  return `mv_${moves.toString(16).padStart(16, "0")}`;
};

/** What the daemon does: ask what is known, pack, carry the package. */
export async function carry(from: Computer, to: Computer, id: string, include: string[] = []) {
  const { commits } = await from.call<{ commits: string[] }>("chat.move.commits", {
    sessionId: SESSION,
  });
  const { known } = await to.call<{ known: string[] }>("chat.move.known", { commits });
  const { manifest } = await from.call<{ manifest: MoveManifest }>("chat.move.pack", {
    sessionId: SESSION,
    moveId: id,
    known,
    to: { location: null, name: "there" },
    include,
  });
  await cp(movesDir(from.profile, id), movesDir(to.profile, id), { recursive: true });
  return manifest;
}

export async function move(from: Computer, to: Computer): Promise<MoveLanded> {
  const id = moveId();
  const manifest = await carry(from, to, id);
  const { landed } = await to.call<{ landed: MoveLanded }>("chat.move.land", { manifest });
  await from.call("chat.move.settle", { sessionId: SESSION, moveId: id, outcome: "left" });
  return landed;
}

export const state = (folder: string) => ({
  status: git(folder, ...EVERYTHING),
  unstaged: git(folder, "diff", "--binary"),
  staged: git(folder, "diff", "--binary", "--cached"),
});

/** A repository with every kind of uncommitted change, and a clone of its last commit. */
export async function twoClones() {
  const a = await temp("a");
  git(a, "init", "-q", "-b", "main");
  for (const [name, text] of Object.entries({ one: "1\n", two: "2\n", three: "3\n", run: "x\n" }))
    await writeFile(join(a, name), text);
  await writeFile(join(a, "blob"), new Uint8Array([0, 10, 20]));
  git(a, "add", "-A");
  git(a, "commit", "-qm", "first");
  const b = await temp("b");
  git(b, "clone", "-q", a, ".");
  await writeFile(join(a, "one"), "1 staged\n");
  git(a, "add", "one");
  await writeFile(join(a, "one"), "1 staged and more\n");
  await writeFile(join(a, "two"), "2 unstaged\n");
  git(a, "rm", "-q", "three");
  await writeFile(join(a, "new file"), "new\n");
  await writeFile(join(a, "blob"), new Uint8Array([0, 99, 98, 97]));
  await chmod(join(a, "run"), 0o755);
  return { a, b };
}
