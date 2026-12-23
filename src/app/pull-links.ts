import { readFile, rename } from "node:fs/promises";
import { join } from "node:path";
import { z } from "zod";
import { type PullLinks as LinkList, type Pull, PullLinkSchema } from "../../shared/git";
import { NewsItemSchema, SeenSchema } from "../github/news";
import { projectPaths } from "../store/paths";
import { atomicWrite } from "../util/atomic";

const storedLink = PullLinkSchema.extend({
  seen: SeenSchema.optional(),
  pending: z.array(NewsItemSchema).optional(),
  rounds: z.number().int().nonnegative().optional(),
  wakeHead: z.string().optional(),
  generation: z.string().optional(),
  headAt: z.number().optional(),
  unavailable: z.boolean().optional(),
});
export type StoredLink = z.infer<typeof storedLink>;

const StoredSchema = z.record(
  z.string(),
  z.object({
    links: z.array(storedLink),
    removed: z.array(z.string()),
  }),
);
type Stored = z.infer<typeof StoredSchema>;

export const pullKey = (pull: Pick<Pull, "repo" | "number">) =>
  `${pull.repo.toLowerCase()}#${pull.number}`;

function publicLinks(state: Stored): LinkList {
  return Object.fromEntries(
    Object.entries(state).flatMap(([sessionId, { links }]) =>
      links.length ? [[sessionId, links.map((link) => PullLinkSchema.parse(link))]] : [],
    ),
  );
}

export class PullLinks {
  readonly #path: string;
  #state?: Promise<Stored>;
  #writes = Promise.resolve();

  constructor(
    cwd: string,
    private readonly changed: (links: LinkList) => void = () => {},
  ) {
    this.#path = join(projectPaths(cwd).flecten, "pulls.json");
  }

  async #load(): Promise<Stored> {
    try {
      return StoredSchema.parse(JSON.parse(await readFile(this.#path, "utf8")));
    } catch (error) {
      if ((error as NodeJS.ErrnoException).code !== "ENOENT") {
        await rename(this.#path, `${this.#path}.invalid-${crypto.randomUUID()}`).catch(
          (failure: NodeJS.ErrnoException) => {
            if (failure.code !== "ENOENT") throw failure;
          },
        );
      }
      return {};
    }
  }

  #read() {
    this.#state ??= this.#load();
    return this.#state;
  }

  #change(edit: (state: Stored) => void) {
    const task = this.#writes.then(async () => {
      const before = await this.#read();
      const current = structuredClone(before);
      edit(current);
      if (JSON.stringify(before) !== JSON.stringify(current)) {
        await atomicWrite(this.#path, `${JSON.stringify(current)}\n`);
        this.#state = Promise.resolve(current);
        const links = publicLinks(current);
        if (JSON.stringify(publicLinks(before)) !== JSON.stringify(links)) this.changed(links);
      }
      return publicLinks(current);
    });
    this.#writes = task.then(
      () => {},
      () => {},
    );
    return task;
  }

  link(sessionId: string, pull: Pull, discovered = false) {
    return this.#change((state) => {
      if (!Object.hasOwn(state, sessionId)) {
        Object.defineProperty(state, sessionId, {
          value: { links: [], removed: [] },
          enumerable: true,
          configurable: true,
          writable: true,
        });
      }
      const session = state[sessionId]!;
      const key = pullKey(pull);
      if (session.removed.includes(key) && discovered) return;
      if (!discovered) session.removed = session.removed.filter((item) => item !== key);
      const existing = session.links.find((link) => pullKey(link.pull) === key);
      if (existing) {
        if (existing.pull.updatedAt <= pull.updatedAt) existing.pull = pull;
      } else session.links.push({ pull, watching: false });
    });
  }

  unlink(sessionId: string, key: string) {
    return this.#change((state) => {
      const session = Object.hasOwn(state, sessionId) ? state[sessionId] : undefined;
      if (!session) return;
      session.links = session.links.filter((link) => pullKey(link.pull) !== key);
      if (!session.removed.includes(key)) session.removed.push(key);
    });
  }

  async list(): Promise<LinkList> {
    return publicLinks(await this.#read());
  }

  async entries(): Promise<{ sessionId: string; key: string; link: StoredLink }[]> {
    return Object.entries(await this.#read()).flatMap(([sessionId, entry]) =>
      entry.links.map((link) => ({ sessionId, key: pullKey(link.pull), link })),
    );
  }

  update(sessionId: string, key: string, edit: (link: StoredLink) => StoredLink) {
    return this.#change((state) => {
      const session = Object.hasOwn(state, sessionId) ? state[sessionId] : undefined;
      if (session)
        session.links = session.links.map((link) =>
          pullKey(link.pull) === key ? edit(link) : link,
        );
    });
  }

  forget(sessionId: string) {
    return this.#change((state) => {
      delete state[sessionId];
    });
  }

  settled() {
    return this.#writes;
  }
}
