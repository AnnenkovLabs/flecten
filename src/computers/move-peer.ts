import { execFile } from "node:child_process";
import { mkdir, readFile, rm, statfs } from "node:fs/promises";
import { homedir } from "node:os";
import { join, win32 } from "node:path";
import { promisify } from "node:util";
import { z } from "zod";
import { MoveFileSchema, MoveIdSchema } from "../../shared/moves";
import { removeProject } from "../../shared/project-index.cjs";
import { allow, body, notFound } from "../daemon/http";
import { DaemonError, json } from "../daemon/problem";
import { bare, folderRecord, movesDir, newFolder, rememberFolder } from "../move/folder";
import { atomicWrite } from "../util/atomic";
import { append, CHUNK, sizeOf } from "./move-files";

const Made = z.object({ cwd: z.string().min(1) });
const Space = z.object({ bytes: z.number().int().nonnegative() });
const Folder = z.object({ name: z.string().min(1).max(4096) });
const Offset = z.coerce.number().int().nonnegative();

async function made(profile: string, id: string) {
  const text = await readFile(folderRecord(profile, id), "utf8").catch(() => undefined);
  return text === undefined ? undefined : Made.parse(JSON.parse(text)).cwd;
}

/** A plain folder name out of the path the chat had elsewhere. */
function folderName(path: string) {
  const name = win32
    .basename(path)
    .replace(/[^\p{L}\p{N}\p{M} ._-]+/gu, "-")
    .replace(/^[ .-]+|[ .]+$/g, "")
    .slice(0, 80);
  return name || "project";
}

/** A new, trusted repository in `~/Flecten` for a chat that comes without a folder here. */
export async function makeFolder(profile: string, id: string, source: string) {
  const known = await made(profile, id);
  if (known) return known;
  // Not `homedir()` alone: Bun keeps its first answer even when HOME changes.
  const root = join(process.env.HOME || homedir(), "Flecten");
  await mkdir(root, { recursive: true });
  const cwd = await newFolder(join(root, folderName(source)));
  try {
    await promisify(execFile)("git", ["init", "-q"], { cwd, timeout: 30_000 });
  } catch (error) {
    await rm(cwd, { recursive: true, force: true });
    throw error;
  }
  await atomicWrite(folderRecord(profile, id), JSON.stringify({ cwd }), 0o600);
  await rememberFolder(profile, cwd);
  return cwd;
}

/**
 * Takes away a folder made for a move that failed, unless something is in it by now. `close` ends
 * what runs in it first: a runtime left there would write the folder back.
 */
export async function removeFolder(
  profile: string,
  id: string,
  close?: (cwd: string) => Promise<unknown>,
) {
  const cwd = await made(profile, id);
  if (!cwd) return;
  if (await bare(cwd).catch(() => false)) {
    await close?.(cwd);
    await rm(cwd, { recursive: true, force: true });
    removeProject(profile, cwd);
  }
  await rm(folderRecord(profile, id), { force: true });
}

export async function removePackage(profile: string, id: string) {
  await rm(movesDir(profile, id), { recursive: true, force: true });
}

/** Unpacking needs the bundle, the objects out of it and the checkout. */
export async function hasSpace(profile: string, bytes: number) {
  const disk = await statfs(profile);
  return disk.bavail * disk.bsize >= bytes * 3;
}

/** `/api/computer/moves/<id>[/folder|/<file>]` for a computer that added this one. */
export async function movesRoute(
  request: Request,
  profile: string,
  [target, part]: (string | undefined)[],
  changed: () => void,
  close: (cwd: string) => Promise<unknown>,
): Promise<Response> {
  const id = MoveIdSchema.safeParse(target);
  if (!id.success) throw notFound();
  const parse = async <T>(schema: z.ZodType<T>) => {
    const parsed = schema.safeParse(await body(request));
    if (!parsed.success) throw new DaemonError(422, "invalid_remote", "invalid request body");
    return parsed.data;
  };
  const url = new URL(request.url);
  if (part === undefined) {
    allow(request, "POST", "DELETE");
    if (request.method === "POST")
      return json({ ok: await hasSpace(profile, (await parse(Space)).bytes) });
    await removePackage(profile, id.data);
    if (url.searchParams.get("failed") === "1") await removeFolder(profile, id.data, close);
    changed();
    return json({ ok: true });
  }
  if (part === "folder") {
    allow(request, "POST");
    const { name } = await parse(Folder);
    const cwd = await makeFolder(profile, id.data, name);
    changed();
    return json({ cwd });
  }
  const file = MoveFileSchema.shape.name.safeParse(part);
  const offset = Offset.safeParse(url.searchParams.get("offset"));
  if (!file.success || !offset.success) throw notFound();
  allow(request, "GET", "PUT");
  const path = join(movesDir(profile, id.data), file.data);
  if (request.method === "PUT") {
    const { ok, size } = await append(path, offset.data, request.body ?? []);
    return json({ size }, ok ? 200 : 409);
  }
  if (!(await sizeOf(path))) throw notFound();
  return new Response(Bun.file(path).slice(offset.data, offset.data + CHUNK), {
    headers: { "content-type": "application/octet-stream", "cache-control": "no-store" },
  });
}
