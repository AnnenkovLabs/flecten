import { readFile, rename } from "node:fs/promises";
import { join } from "node:path";
import { z } from "zod";
import { LedAccessSchema } from "../../../shared/chats";
import { projectPaths } from "../../store/paths";
import { atomicWrite } from "../../util/atomic";

export const ChatStateSchema = z.enum([
  "working",
  "asking",
  "finished",
  "failed",
  "stopped",
  "interrupted",
]);
export type ChatState = z.infer<typeof ChatStateSchema>;

const LinkSchema = z.object({
  /** The led chat. */
  chat: z.string().min(1),
  leader: z.string().min(1),
  title: z.string(),
  model: z.string().optional(),
  sandboxId: z.string().optional(),
  /** False when the leader only wrote to a chat that already existed. */
  started: z.boolean(),
  state: ChatStateSchema,
  delivered: z.boolean(),
  /** Questions the leader has already heard about. */
  questionIds: z.array(z.string()),
  /** Set when the leader lives on another computer: it asks for news, nothing wakes it here. */
  away: z.object({ computer: z.string() }).optional(),
  /** What the leader may do there; the chat never gets more. */
  access: LedAccessSchema.optional(),
  /** Id of the news a leader elsewhere was offered; gone with the next change. */
  news: z.string().optional(),
});
export type ChatLink = z.infer<typeof LinkSchema>;

const StoredSchema = z.object({
  links: z.array(LinkSchema),
  /** Ids of the news that already woke a chat here, so none runs twice. */
  woken: z.array(z.string()).default([]),
});
type Stored = z.infer<typeof StoredSchema>;
const WOKEN = 50;

/** Who leads whom, in `.flecten/chats.json`. */
export class ChatLinks {
  readonly #path: string;
  #state?: Promise<Stored>;
  #writes: Promise<unknown> = Promise.resolve();

  constructor(cwd: string) {
    this.#path = join(projectPaths(cwd).flecten, "chats.json");
  }

  async #load(): Promise<Stored> {
    try {
      return StoredSchema.parse(JSON.parse(await readFile(this.#path, "utf8")));
    } catch (error) {
      if ((error as NodeJS.ErrnoException).code !== "ENOENT")
        await rename(this.#path, `${this.#path}.invalid-${crypto.randomUUID()}`).catch(
          (failure: NodeJS.ErrnoException) => {
            if (failure.code !== "ENOENT") throw failure;
          },
        );
      return { links: [], woken: [] };
    }
  }

  async #read(): Promise<Stored> {
    await this.#writes;
    this.#state ??= this.#load();
    return this.#state;
  }

  async list(): Promise<ChatLink[]> {
    return (await this.#read()).links;
  }

  async woken(id: string): Promise<boolean> {
    return (await this.#read()).woken.includes(id);
  }

  async get(chat: string): Promise<ChatLink | undefined> {
    return (await this.list()).find((link) => link.chat === chat);
  }

  /** Edits run one after another; the file is written only when something changed. */
  change(edit: (links: ChatLink[]) => ChatLink[]): Promise<void> {
    return this.#write((stored) => ({ ...stored, links: edit(stored.links) }));
  }

  noteWoken(id: string): Promise<void> {
    return this.#write((stored) => ({ ...stored, woken: [...stored.woken, id].slice(-WOKEN) }));
  }

  #write(edit: (stored: Stored) => Stored): Promise<void> {
    const task = this.#writes.then(async () => {
      this.#state ??= this.#load();
      const before = await this.#state;
      const next = edit(structuredClone(before));
      if (JSON.stringify(before) === JSON.stringify(next)) return;
      await atomicWrite(this.#path, `${JSON.stringify(next)}\n`);
      this.#state = Promise.resolve(next);
    });
    this.#writes = task.catch(() => undefined);
    return task;
  }

  put(link: ChatLink) {
    return this.change((links) => [...links.filter((entry) => entry.chat !== link.chat), link]);
  }

  update(chat: string, edit: (link: ChatLink) => Partial<ChatLink>) {
    return this.change((links) =>
      links.map((link) => (link.chat === chat ? { ...link, ...edit(link) } : link)),
    );
  }

  /** A deleted chat neither leads nor is led. */
  forget(chat: string) {
    return this.change((links) =>
      links.filter((link) => link.chat !== chat && link.leader !== chat),
    );
  }

  settled() {
    return this.#writes;
  }
}
