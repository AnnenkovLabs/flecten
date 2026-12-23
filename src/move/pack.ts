import { createHash } from "node:crypto";
import { createReadStream } from "node:fs";
import { mkdir, rename, rm, stat } from "node:fs/promises";
import { hostname } from "node:os";
import { join, relative, sep } from "node:path";
import { type MoveFile, type MoveManifest, MoveManifestSchema } from "../../shared/moves";
import { atomicWrite } from "../util/atomic";
import { canonicalPath } from "../util/canonical-path";
import { packChatBundle } from "./chat";
import { MoveError } from "./error";
import {
  checkSubmodules,
  type Folder,
  findRepo,
  head,
  headRef,
  includable,
  inspectFolder,
  merging,
  rootCommit,
  type Snapshot,
  shadowFolder,
  snapshot,
} from "./folder-state";
import { line, mustGit, nul, scanGit, tryGit } from "./git";
import type { Mark } from "./mark";

const MAX_PACKAGE_BYTES = 2 * 1024 ** 3;
const MAX_KNOWN = 200;

export const refsOf = (moveId: string) => `refs/flecten/move/${moveId}`;

export interface PackInput {
  /** Project folder of the chat; its state folder keeps the session. */
  cwd: string;
  /** Folder the chat works in: `cwd` or its sandbox. */
  folder: string;
  /** Package folder, made here. */
  dir: string;
  sessionId: string;
  moveId: string;
  title: string;
  known: readonly string[];
  include: readonly string[];
  /** How the chat arrived here: an empty folder has to say so to the one it came from. */
  arrived?: Pick<Mark, "renamed"> | undefined;
  signal: AbortSignal;
}

export interface Packed {
  manifest: MoveManifest;
  /** The folder as it leaves; null when it holds nothing. */
  left: { folder: string; tip: string; tree: string } | null;
}

/** Commits of `known` that this repository has with their whole history, newest first. */
export async function knownCommits(folder: Folder, known: readonly string[]): Promise<string[]> {
  if (!known.length) return [];
  // shortcut: a shallow clone claims nothing and gets the whole history; walk the boundaries if
  // moves into shallow clones become common.
  const shallow = await line(folder.git, ["rev-parse", "--is-shallow-repository"]);
  if (shallow === "true") return [];
  const found = await mustGit(folder.git, ["cat-file", "--batch-check"], `${known.join("\n")}\n`);
  return found
    .split("\n")
    .filter((entry) => entry.split(" ")[1] === "commit")
    .map((entry) => entry.split(" ")[0] as string)
    .slice(0, MAX_KNOWN);
}

/** Changed LFS files whose content no remote holds would arrive as empty pointers. */
async function checkLfs(folder: Folder, base: string | undefined, work: string): Promise<void> {
  if (!(await tryGit(folder.git, ["config", "--get", "filter.lfs.clean"])).ok) return;
  const changed = base
    ? await mustGit(folder.git, ["diff", "--name-only", "-z", "--diff-filter=d", base, work])
    : await mustGit(folder.git, ["ls-tree", "-r", "-z", "--name-only", "--full-tree", work]);
  if (!changed) return;
  const attributes = nul(
    await mustGit(folder.git, ["check-attr", "-z", "--stdin", "filter"], changed),
  );
  const lfs = new Set<string>();
  for (let index = 0; index + 2 < attributes.length; index += 3)
    if (attributes[index + 2] === "lfs") lfs.add(attributes[index] as string);
  if (!lfs.size) return;
  const blobs = new Map<string, string>();
  const listed = await mustGit(folder.git, ["ls-tree", "-r", "-z", "--full-tree", work]);
  for (const entry of nul(listed)) {
    const tab = entry.indexOf("\t");
    const path = entry.slice(tab + 1);
    if (lfs.has(path)) blobs.set(entry.slice(0, tab).split(" ")[2] as string, path);
  }
  const unpushed = new Set(blobs.keys());
  // Every object of every remote-tracking branch, too many to keep: read as it comes.
  const reachable = ["rev-list", "--objects", "--no-object-names", "--missing=allow-promisor"];
  await scanGit(folder.git, [...reachable, "--remotes"], (id) => {
    unpushed.delete(id);
    return unpushed.size === 0;
  });
  const [first] = unpushed;
  if (first)
    throw new MoveError("lfs", `${blobs.get(first)} is in Git LFS and only on this computer.`);
}

function withoutCredentials(origin: string): string {
  const url = URL.parse(origin);
  if (!url?.password && !url?.username) return origin;
  if (url.protocol === "ssh:") url.password = "";
  else {
    url.username = "";
    url.password = "";
  }
  return url.href;
}

async function packCode(input: PackInput, folder: Folder, prefix: string) {
  const { dir, moveId, signal } = input;
  const scratch = join(dir, "scratch");
  const allowed = new Set(input.include.length ? await includable(folder) : []);
  const stray = input.include.find((path) => !allowed.has(path));
  if (stray) throw new MoveError("failed", `${stray} is not a file the project lets travel.`);
  if (folder.own && (await merging(folder)))
    throw new MoveError("merge", "A merge, rebase or unresolved conflict is under way.");
  const take = (name: string): Promise<Snapshot> =>
    snapshot(folder, join(scratch, name), input.include);
  const refs = refsOf(moveId);
  const file = join(dir, "code.bundle");
  for (let attempt = 0; ; attempt += 1) {
    signal.throwIfAborted();
    const before = await head(folder);
    const snap = await take("index");
    const tip = before ?? (await rootCommit(folder));
    const submodules = folder.own && (await checkSubmodules(folder, snap.indexFile));
    const known = await knownCommits(folder, input.known);
    await checkLfs(folder, known[0], snap.work);
    const index = folder.own ? snap.index : await line(folder.git, ["rev-parse", `${tip}^{tree}`]);
    const commit = (tree: string, message: string) =>
      line(folder.git, ["commit-tree", tree, "-p", tip, "-m", message]);
    const work = await commit(snap.work, "flecten: work");
    const commits = { tip, work, index: await commit(index, "flecten: index") };
    try {
      for (const [name, value] of Object.entries(commits))
        await mustGit(folder.git, ["update-ref", `${refs}/${name}`, value]);
      await mustGit(folder.git, [
        "bundle",
        "create",
        `${file}.tmp`,
        ...Object.keys(commits).map((name) => `${refs}/${name}`),
        ...known.map((id) => `^${id}`),
      ]);
    } finally {
      for (const name of Object.keys(commits))
        await tryGit(folder.git, ["update-ref", "-d", `${refs}/${name}`]);
    }
    const again = await take("again");
    if (again.work === snap.work && again.index === snap.index && (await head(folder)) === before) {
      await rename(`${file}.tmp`, file);
      const ref = await headRef(folder);
      const origin = folder.own
        ? (await tryGit(folder.git, ["config", "--get", "remote.origin.url"])).stdout.trim()
        : "";
      const current = folder.own && ref ? ref.slice("refs/heads/".length) : null;
      const renamed = input.arrived?.renamed;
      return {
        git: {
          // A name given on arrival is not the person's: the work goes on under the one it had.
          branch: renamed && renamed.to === current ? renamed.from : current,
          tip,
          work,
          index,
          origin: origin ? withoutCredentials(origin) : null,
          prefix,
          submodules,
        },
        left: { folder: input.folder, tip, tree: snap.work },
      };
    }
    if (attempt) throw new MoveError("changed", "Files changed while they were being packed.");
  }
}

export async function describeFile(dir: string, name: MoveFile["name"], signal: AbortSignal) {
  const path = join(dir, name);
  const hash = createHash("sha256");
  for await (const chunk of createReadStream(path, { signal })) hash.update(chunk);
  return { name, bytes: (await stat(path)).size, sha256: hash.digest("hex") };
}

export async function buildPackage(input: PackInput): Promise<Packed> {
  const { cwd, dir, moveId, sessionId, signal } = input;
  await rm(dir, { recursive: true, force: true });
  await mkdir(dir, { recursive: true, mode: 0o700 });
  const scratch = join(dir, "scratch");
  try {
    let folder = await findRepo(input.folder, signal);
    let empty = false;
    if (!folder) {
      folder = await shadowFolder(input.folder, scratch, signal);
      empty = (await inspectFolder(folder)) === 0 && !input.arrived;
    }
    const project = folder.own ? await findRepo(cwd, signal) : undefined;
    const prefix = project ? relative(project.top, canonicalPath(cwd)).split(sep).join("/") : "";
    const code = empty ? undefined : await packCode(input, folder, prefix);
    await packChatBundle(cwd, sessionId, join(dir, "chat.bundle"), scratch, signal);
    const files = [await describeFile(dir, "chat.bundle", signal)];
    if (code) files.push(await describeFile(dir, "code.bundle", signal));
    if (files.reduce((sum, file) => sum + file.bytes, 0) > MAX_PACKAGE_BYTES)
      throw new MoveError("too_large", "The chat and its files are larger than 2 GiB.");
    const manifest = MoveManifestSchema.parse({
      version: 1,
      id: moveId,
      sessionId,
      title: input.title,
      from: { name: hostname(), cwd: canonicalPath(input.folder) },
      files,
      git: code?.git ?? null,
    });
    await rm(scratch, { recursive: true, force: true });
    await atomicWrite(join(dir, "manifest.json"), `${JSON.stringify(manifest)}\n`, 0o600);
    return { manifest, left: code?.left ?? null };
  } catch (error) {
    await rm(dir, { recursive: true, force: true });
    throw error;
  }
}
