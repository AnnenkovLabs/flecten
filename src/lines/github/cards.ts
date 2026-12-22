import { readdir } from "node:fs/promises";
import { join } from "node:path";
import type { AtlasBoard, AtlasCard } from "../../../shared/atlas";
import { Atlas } from "../../atlas/atlas";
import type { Space } from "../../atlas/space";
import type { SandboxRecord } from "../../sandbox/registry";
import { localDate } from "../../util/local-time";
import type { GitHub } from "./github";
import { Pull } from "./schemas";

/** Atlas cards that carry a pull request: linked when a line opens one, moved to done when it merges. */
export class Cards {
  constructor(private gh: GitHub) {}

  private async spaces() {
    const projects = new Set([...(await this.gh.owners()).values()].map((o) => o.project));
    const atlases = [...projects].map((path) => new Atlas(path));
    return {
      spaces: [
        this.gh.home.options.atlas.space("personal"),
        ...atlases.map((a) => a.space("project")),
      ],
      close: () => {
        for (const atlas of atlases) atlas.close();
      },
    };
  }

  private async boards(space: Space, signal: AbortSignal) {
    const names = await readdir(join(space.root, "boards")).catch(() => [] as string[]);
    const boards: AtlasBoard[] = [];
    for (const name of names)
      boards.push(
        (await space.board(`boards/${name}`, signal).catch(() => undefined)) as AtlasBoard,
      );
    return boards.filter(Boolean);
  }

  private async each(visit: (space: Space, board: AtlasBoard, card: AtlasCard) => Promise<void>) {
    const signal = AbortSignal.timeout(60_000);
    const { spaces, close } = await this.spaces();
    try {
      for (const space of spaces)
        for (const board of await this.boards(space, signal))
          for (const card of board.cards) await visit(space, board, card);
    } finally {
      close();
    }
  }

  /** A line opened a pull request from a task: the card of that session shows it. */
  async opened(repo: string, number: number, url: string, box: SandboxRecord) {
    const session = box.owner.sessionId;
    if (!session) return;
    await this.each(async (space, board, card) => {
      if (card.sessionId === session && !card.pullRequest)
        await space.card(
          board.path,
          { ...card, pullRequest: { repo, number, url, state: "open" } } satisfies AtlasCard,
          AbortSignal.timeout(20_000),
        );
    });
  }

  /** Linked open pull requests: a merge moves the card to the first done column, a close only says so. */
  async poll() {
    await this.each(async (space, board, card) => {
      const link = card.pullRequest;
      if (link?.state !== "open") return;
      const { data } = await this.gh
        .get(link.repo, `/repos/${link.repo}/pulls/${link.number}`, Pull)
        .catch(() => ({ data: undefined }));
      if (!data || data.state === "open") return;
      const merged = !!data.merged_at;
      const done = board.columns.find((c) => c.role === "done");
      const note = merged
        ? `Merged in ${link.url} on ${localDate()}.`
        : `Closed without merging on ${localDate()}.`;
      await space.card(
        board.path,
        {
          ...card,
          status: merged && done ? done.id : card.status,
          description: (card.description ? `${card.description}\n\n` : "") + note,
          pullRequest: { ...link, state: merged ? "merged" : "closed" },
        } satisfies AtlasCard,
        AbortSignal.timeout(20_000),
      );
    });
  }
}
