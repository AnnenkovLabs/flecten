import { mkdir, readFile } from "node:fs/promises";
import { z } from "zod";
import {
  type AtlasBoard,
  type AtlasBoardMeta,
  AtlasBoardMetaSchema,
  type AtlasCard,
  AtlasCardSchema,
  type LocalAtlasSpace,
} from "../../shared/atlas";
import { atomicWrite } from "../util/atomic";
import {
  AtlasError,
  checkedPath,
  children,
  optionalText,
  revision,
  segment,
  validPath,
} from "./files";
import { splitPage } from "./frontmatter";

export function boardPath(path: string) {
  const parts = validPath(path).split("/");
  if (parts.length !== 2 || parts[0] !== "boards") throw new AtlasError("invalid_path");
  return path;
}

export function cardPath(board: string, id: string) {
  return `${boardPath(board)}/cards/${segment(id)}.md`;
}

export function cardLocation(path: string) {
  const parts = path.split("/");
  const [area, board, folder, file] = parts;
  if (parts.length === 4 && area === "boards" && folder === "cards" && file?.endsWith(".md"))
    return { board: `${area}/${board}`, id: file.slice(0, -3) };
}

export async function boardMeta(root: string, path: string, signal: AbortSignal) {
  const file = checkedPath(root, `${boardPath(path)}/board.json`);
  return AtlasBoardMetaSchema.parse(JSON.parse(await readFile(file, { encoding: "utf8", signal })));
}

function parseCard(text: string) {
  const { fields, body } = splitPage(text);
  return AtlasCardSchema.parse({
    ...fields,
    description: body.trim() ? body : "",
    revision: revision(text),
  });
}

export async function readBoard(
  root: string,
  space: LocalAtlasSpace,
  path: string,
  signal: AbortSignal,
): Promise<AtlasBoard> {
  const meta = await boardMeta(root, path, signal);
  const cards: AtlasCard[] = [];
  for (const file of await children(checkedPath(root, `${path}/cards`))) {
    if (!file.isFile() || !file.name.endsWith(".md")) continue;
    const target = checkedPath(root, `${path}/cards/${file.name}`);
    cards.push(parseCard(await readFile(target, { encoding: "utf8", signal })));
  }
  return { ...meta, space, path, cards };
}

export async function saveBoard(
  root: string,
  path: string,
  board: AtlasBoardMeta,
  signal: AbortSignal,
) {
  const file = checkedPath(root, `${boardPath(path)}/board.json`);
  const current = await optionalText(file, signal);
  const now = new Date().toISOString();
  const previous =
    current === undefined ? undefined : AtlasBoardMetaSchema.parse(JSON.parse(current));
  const meta = AtlasBoardMetaSchema.parse({
    ...board,
    createdAt: previous?.createdAt ?? now,
    updatedAt: now,
  });
  await mkdir(checkedPath(root, `${path}/cards`), { recursive: true });
  await atomicWrite(file, JSON.stringify(meta, null, 2), undefined, signal);
}

// No defaults here: an omitted field must stay as the card has it, and Zod fills defaults
// even through `.optional()`.
export const AgentCardSchema = z.object({
  id: AtlasCardSchema.shape.id.optional(),
  title: AtlasCardSchema.shape.title.optional(),
  status: AtlasCardSchema.shape.status.optional(),
  description: AtlasCardSchema.shape.description.unwrap().optional(),
  priority: AtlasCardSchema.shape.priority.unwrap().optional(),
  milestone: AtlasCardSchema.shape.milestone,
});

type AgentCard = z.infer<typeof AgentCardSchema> & { id: string };

export async function saveCard(
  root: string,
  board: string,
  input: AtlasCard | AgentCard,
  signal: AbortSignal,
  sessionId?: string,
) {
  const id = input.id;
  const file = checkedPath(root, cardPath(board, id));
  const current = await optionalText(file, signal);
  const previous = current === undefined ? undefined : parseCard(current);
  if ("revision" in input && input.revision !== undefined && input.revision !== previous?.revision)
    throw new AtlasError("conflict", previous?.revision ?? null);
  const agent = sessionId !== undefined;
  if (agent && !previous) {
    const missing = (["title", "status"] as const).filter((name) => input[name] === undefined);
    if (missing.length) throw new Error(`A new card needs ${missing.join(" and ")}.`);
  }
  // The only field the agent may change on the person's card.
  const own = input.status === undefined ? {} : { status: input.status };
  const now = new Date().toISOString();
  const card = AtlasCardSchema.parse({
    sessionId: sessionId ?? null,
    // The person saves the whole card, so a field missing there was cleared.
    ...(agent ? previous : {}),
    ...(agent && previous?.author === "user" ? own : input),
    id,
    author: previous?.author ?? (agent ? "agent" : "user"),
    createdAt: previous?.createdAt ?? now,
    updatedAt: now,
  });
  const { description, revision: _revision, ...fields } = card;
  const text = `---\n${Bun.YAML.stringify(fields, null, 2).trimEnd()}\n---\n${description}`;
  await atomicWrite(file, text, undefined, signal);
  return { id, revision: revision(text) };
}

const LegacyCard = AtlasCardSchema.omit({ status: true, revision: true, description: true }).extend(
  {
    columnId: AtlasCardSchema.shape.status,
    description: z.string().optional(),
    prompt: z.string().optional(),
  },
);
export const KanbanStateSchema = z.object({
  version: z.literal(1),
  boards: z.array(
    AtlasBoardMetaSchema.extend({
      scope: z.discriminatedUnion("kind", [
        z.object({ kind: z.literal("project"), path: z.string() }),
        z.object({ kind: z.literal("projects"), paths: z.array(z.string()) }),
        z.object({ kind: z.literal("all") }),
      ]),
      cards: z.array(LegacyCard).default([]),
    }),
  ),
});
