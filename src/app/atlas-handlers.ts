import { z } from "zod";
import { AtlasBoardMetaSchema, AtlasCardSchema, LocalAtlasSpaceSchema } from "../../shared/atlas";
import { cardPath } from "../atlas/boards";
import { AtlasError, validPath } from "../atlas/files";
import { unfinished } from "./atlas-unfinished";
import { atServerHome } from "./server-commands";
import { type CommandInput, count, required } from "./server-input";
import type { Handler } from "./server-session-handlers";
import type { AppService } from "./service-types";

export const ATLAS_COMMANDS = [
  "atlas.tree",
  "atlas.read",
  "atlas.write",
  "atlas.move",
  "atlas.delete",
  "atlas.trash.list",
  "atlas.trash.restore",
  "atlas.search",
  "atlas.link",
  "atlas.board.get",
  "atlas.board.save",
  "atlas.card.save",
  "atlas.card.delete",
  "atlas.proposals.list",
  "atlas.proposals.accept",
  "atlas.proposals.reject",
  "atlas.unfinished",
  "atlas.import.kanban",
  "memory.list",
  "memory.forget",
] as const;
export type AtlasCommandType = (typeof ATLAS_COMMANDS)[number];

export function atlasHandlers(app: AppService): Record<AtlasCommandType, Handler> {
  const space = (command: CommandInput) =>
    app.atlas.space(LocalAtlasSpaceSchema.parse(command.space));
  const path = (command: CommandInput) => validPath(required(command, "path"));
  const timeout = () => AbortSignal.timeout(60_000);
  const handlers: Record<AtlasCommandType, Handler> = {
    "atlas.tree": async (input) => (await space(input).catalog(timeout())).tree,
    "atlas.read": (input) => space(input).read(path(input), timeout()),
    "atlas.write": (input) =>
      space(input).write(
        path(input),
        z.string().parse(input.text),
        z.string().nullable().parse(input.expectedRevision),
        timeout(),
      ),
    "atlas.move": (input) =>
      space(input).move(required(input, "from"), required(input, "to"), timeout()),
    "atlas.delete": (input) => space(input).trash(path(input), timeout()),
    "atlas.trash.list": async (input) => ({ items: await space(input).trashList(timeout()) }),
    "atlas.trash.restore": (input) => space(input).restore(required(input, "id"), timeout()),
    "atlas.search": async (input) => ({
      hits: await app.atlas.search(
        required(input, "query"),
        timeout(),
        LocalAtlasSpaceSchema.optional().parse(input.space),
        count(input.limit, "limit"),
      ),
    }),
    "atlas.link": (input) =>
      space(input).link(path(input), required(input, "sessionId"), timeout()),
    "atlas.board.get": (input) => space(input).board(path(input), timeout()),
    "atlas.board.save": (input) =>
      space(input).saveBoard(path(input), AtlasBoardMetaSchema.parse(input.board), timeout()),
    "atlas.card.save": async (input) => {
      const { revision } = await space(input).card(
        required(input, "board"),
        AtlasCardSchema.parse(input.card),
        timeout(),
      );
      return { revision };
    },
    "atlas.card.delete": (input) =>
      space(input).trash(cardPath(required(input, "board"), required(input, "id")), timeout()),
    "atlas.proposals.list": async (input) => ({
      proposals: await app.atlas.proposals.list(
        timeout(),
        LocalAtlasSpaceSchema.optional().parse(input.space),
        input.path === undefined ? undefined : path(input),
      ),
    }),
    "atlas.proposals.accept": (input) =>
      app.atlas.accept(required(input, "id"), timeout(), z.string().optional().parse(input.text)),
    "atlas.proposals.reject": (input) => app.atlas.reject(required(input, "id"), timeout()),
    "atlas.unfinished": async () => ({ items: await unfinished(app, timeout()) }),
    "atlas.import.kanban": (input) => app.atlas.importKanban(input.state, timeout()),
    "memory.list": async () => ({
      records: (await app.memory.list())
        .filter(
          (record) =>
            record.status === "active" &&
            (!record.expiresAt || Date.parse(record.expiresAt) > Date.now()),
        )
        .map(({ id, topics, content, kind, sources, createdAt }) => ({
          id,
          topic: topics?.[0] ?? "",
          text: content,
          kind,
          sources,
          created: createdAt,
        })),
    }),
    "memory.forget": async (input) => {
      const id = required(input, "id");
      const record = (await app.memory.list()).find((item) => item.id === id);
      if (!record) throw new AtlasError("not_found");
      await app.memory.forget(id, record.revision);
      return {};
    },
  };
  // The third space, "Server", is the personal space of the linked server: its Atlas commands travel the link.
  return Object.fromEntries(
    Object.entries(handlers).map(([name, handler]) => [
      name,
      (input: CommandInput) =>
        input.space === "server" ? atServerHome({ ...input, space: "personal" }) : handler(input),
    ]),
  ) as Record<AtlasCommandType, Handler>;
}
