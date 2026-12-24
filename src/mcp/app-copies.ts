import { createHash } from "node:crypto";
import { readdir, readFile, rm, stat } from "node:fs/promises";
import { join } from "node:path";
import { z } from "zod";
import { type McpApp, McpAppSchema } from "../../shared/mcp";
import { atomicWrite } from "../util/atomic";

/** Widget pages kept on disk so an old chat can show them while the server is off. */
const MAX_COPIES = 200;
const Copy = z.object({ server: z.string(), uri: z.string(), app: McpAppSchema });

const folderOf = (data: string) => join(data, "mcp-apps");
const fileOf = (data: string, server: string, uri: string) =>
  join(folderOf(data), `${createHash("sha256").update(`${server}\0${uri}`).digest("hex")}.json`);

async function copies(data: string): Promise<string[]> {
  const folder = folderOf(data);
  const names = await readdir(folder).catch(() => []);
  return names.filter((name) => name.endsWith(".json")).map((name) => join(folder, name));
}

async function load(path: string) {
  try {
    return Copy.safeParse(JSON.parse(await readFile(path, "utf8"))).data;
  } catch {
    return undefined;
  }
}

export async function saveAppCopy(
  data: string,
  server: string,
  uri: string,
  app: McpApp,
): Promise<void> {
  await atomicWrite(fileOf(data, server, uri), JSON.stringify({ server, uri, app }), 0o600);
  const all = await copies(data);
  if (all.length <= MAX_COPIES) return;
  const aged = await Promise.all(
    all.map(async (path) => ({
      path,
      at: (await stat(path).catch(() => undefined))?.mtimeMs ?? 0,
    })),
  );
  aged.sort((left, right) => left.at - right.at);
  await Promise.all(
    aged.slice(0, all.length - MAX_COPIES).map(({ path }) => rm(path, { force: true })),
  );
}

export async function readAppCopy(
  data: string,
  server: string,
  uri: string,
): Promise<McpApp | undefined> {
  return (await load(fileOf(data, server, uri)))?.app;
}

export async function removeAppCopies(data: string, server: string): Promise<void> {
  for (const path of await copies(data))
    if ((await load(path))?.server === server) await rm(path, { force: true });
}
