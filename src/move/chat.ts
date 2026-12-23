import { mkdir, readFile, rm, writeFile } from "node:fs/promises";
import { join } from "node:path";
import { z } from "zod";
import type { Event } from "../core/types";
import { readTolerant } from "../store/events/envelope";
import { forkPageReferences } from "../store/events/fork";
import { isValidSessionId } from "../store/events/index";
import { projectPaths, sessionPaths } from "../store/paths";
import { atomicWrite } from "../util/atomic";
import { canonicalPath } from "../util/canonical-path";
import { MoveError } from "./error";
import { type Git, gitIn, line, mustGit, nul, tryGit } from "./git";
import { MARK_FILE } from "./mark";

const REF = "refs/flecten/chat";
const ORIGIN = "origin.json";
const OriginSchema = z.object({ cwd: z.string().min(1) });

/** A bare store with no user configuration and no conversion: the chat travels byte for byte. */
async function chatRepo(scratch: string, workTree: string, signal: AbortSignal): Promise<Git> {
  const repo = join(scratch, "chat");
  await rm(repo, { recursive: true, force: true });
  await mkdir(repo, { recursive: true });
  const env = { GIT_CONFIG_NOSYSTEM: "1", GIT_CONFIG_GLOBAL: "/dev/null" };
  await mustGit(gitIn(repo, signal, env), ["init", "--quiet"]);
  const gitDir = join(repo, ".git");
  await mkdir(join(gitDir, "info"), { recursive: true });
  await writeFile(
    join(gitDir, "info", "attributes"),
    "* -text -filter -eol -ident -working-tree-encoding\n",
  );
  return gitIn(workTree, signal, { ...env, GIT_DIR: gitDir, GIT_WORK_TREE: workTree });
}

/** The session, its Worker and the child sessions whose logs its journals point at. */
async function sessionFolders(cwd: string, sessionId: string): Promise<string[]> {
  const ids = new Set([sessionId, `${sessionId}_worker`]);
  const visit = (event: Event) => {
    if (event.type !== "worker.event" && event.type !== "subagent.event") return;
    const child = event.event.sessionId;
    if (child && isValidSessionId(child)) ids.add(child);
    visit(event.event);
  };
  for (const id of [...ids]) {
    for (const { event } of (await readTolerant(sessionPaths(cwd, id).events)).envelopes)
      visit(event);
  }
  return [...ids];
}

export async function packChatBundle(
  cwd: string,
  sessionId: string,
  file: string,
  scratch: string,
  signal: AbortSignal,
): Promise<void> {
  const state = projectPaths(cwd).flecten;
  const git = await chatRepo(scratch, state, signal);
  const folders: string[] = [];
  for (const id of await sessionFolders(cwd, sessionId)) {
    if (await Bun.file(sessionPaths(cwd, id).events).exists()) folders.push(`sessions/${id}`);
  }
  await mustGit(git, [
    "add",
    "-f",
    "--",
    ...folders,
    ...folders.map((folder) => `:(exclude)${folder}/${MARK_FILE}`),
  ]);
  const origin = await line(
    git,
    ["hash-object", "-w", "--stdin"],
    JSON.stringify({ cwd: canonicalPath(cwd) }),
  );
  await mustGit(git, ["update-index", "--add", "--cacheinfo", `100644,${origin},${ORIGIN}`]);
  const commit = await line(git, [
    "commit-tree",
    await line(git, ["write-tree"]),
    "-m",
    "flecten: chat",
  ]);
  await mustGit(git, ["update-ref", REF, commit]);
  await mustGit(git, ["bundle", "create", file, REF]);
}

/** Writes the chat of a bundle into `staging/sessions`, with its paths moved to this computer. */
export async function unpackChatBundle(
  file: string,
  staging: string,
  scratch: string,
  cwd: string,
  sessionId: string,
  signal: AbortSignal,
): Promise<string[]> {
  await rm(staging, { recursive: true, force: true });
  await mkdir(staging, { recursive: true, mode: 0o700 });
  const git = await chatRepo(scratch, staging, signal);
  await mustGit(git, ["fetch", "--quiet", "--no-tags", file, `${REF}:${REF}`]);
  const folders = new Set<string>();
  for (const entry of nul(await mustGit(git, ["ls-tree", "-r", "-z", "--full-tree", REF]))) {
    const tab = entry.indexOf("\t");
    const path = entry.slice(tab + 1);
    const parts = path.split("/");
    const plain = entry.startsWith("100644 ") || entry.startsWith("100755 ");
    const inSession =
      parts[0] === "sessions" && parts.length > 2 && isValidSessionId(parts[1] ?? "");
    if (!plain || (path !== ORIGIN && !inSession) || parts.some((p) => p === ".." || p === ".git"))
      throw new MoveError("failed", `The chat package holds ${path}.`);
    if (inSession) folders.add(parts[1] as string);
  }
  if (!folders.has(sessionId))
    throw new MoveError("failed", "The chat package does not hold this chat.");
  await mustGit(git, ["read-tree", REF]);
  await mustGit(git, ["checkout-index", "-a", "-f", `--prefix=${staging}/`]);
  const origin = OriginSchema.parse(JSON.parse(await readFile(join(staging, ORIGIN), "utf8")));
  for (const id of [sessionId, `${sessionId}_worker`]) {
    if (folders.has(id)) await relocate(join(staging, "sessions", id), origin.cwd, cwd, id);
  }
  const events = join(staging, "sessions", sessionId, "events.jsonl");
  if (!(await readTolerant(events)).envelopes.length)
    throw new MoveError("failed", "The chat package has no readable history.");
  return [...folders];
}

/** Compaction summaries name pages and logs by their absolute paths on the other computer. */
async function relocate(folder: string, from: string, to: string, id: string): Promise<void> {
  const file = join(folder, "events.jsonl");
  const text = await readFile(file, "utf8").catch(() => undefined);
  if (text === undefined) return;
  const paths = { source: sessionPaths(from, id), target: sessionPaths(to, id) };
  const lines = text.split("\n").map((raw) => {
    try {
      const envelope = JSON.parse(raw);
      const type = envelope.event?.type;
      if (type !== "context.compacted" && type !== "worker.event") return raw;
      return JSON.stringify({ ...envelope, event: forkPageReferences(envelope.event, paths) });
    } catch {
      // A line the other computer could not read stays as it was.
      return raw;
    }
  });
  await atomicWrite(file, lines.join("\n"), 0o600);
}

export async function verifyBundle(git: Git, file: string): Promise<void> {
  const verified = await tryGit(git, ["bundle", "verify", file]);
  if (!verified.ok) throw new MoveError("failed", `The package is damaged: ${verified.stderr}`);
}
