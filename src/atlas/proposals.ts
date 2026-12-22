import { randomUUID } from "node:crypto";
import { readFile, unlink } from "node:fs/promises";
import {
  AtlasProposalSchema,
  type LocalAtlasSpace,
  LocalAtlasSpaceSchema,
  type AtlasProposal as WireProposal,
} from "../../shared/atlas";
import { atomicWrite } from "../util/atomic";
import { checkedPath, children, locked, rootPath, segment } from "./files";

// Proposals on disk belong to a folder of this computer, never to the server space.
const LocalProposalSchema = AtlasProposalSchema.extend({ space: LocalAtlasSpaceSchema });
type AtlasProposal = WireProposal & { space: LocalAtlasSpace };

export class Proposals {
  readonly root: string;
  constructor(readonly state: string) {
    this.root = rootPath(state, "atlas-proposals");
  }

  async add(input: Omit<AtlasProposal, "id" | "createdAt">, signal: AbortSignal) {
    const proposal = LocalProposalSchema.parse({
      ...input,
      id: randomUUID(),
      createdAt: new Date().toISOString(),
    });
    const file = checkedPath(this.root, `${proposal.id}.json`);
    await atomicWrite(file, JSON.stringify(proposal, null, 2), 0o600, signal);
    return proposal;
  }

  async #read(file: string, signal: AbortSignal) {
    return LocalProposalSchema.parse(
      JSON.parse(await readFile(file, { encoding: "utf8", signal })),
    );
  }

  async list(signal: AbortSignal, space?: LocalAtlasSpace, path?: string) {
    const proposals: AtlasProposal[] = [];
    for (const item of await children(checkedPath(this.root))) {
      if (!item.isFile() || !item.name.endsWith(".json")) continue;
      const value = await this.#read(checkedPath(this.root, item.name), signal);
      if ((!space || value.space === space) && (!path || value.path === path))
        proposals.push(value);
    }
    return proposals;
  }

  resolve<T>(id: string, signal: AbortSignal, decide: (proposal: AtlasProposal) => Promise<T>) {
    const file = checkedPath(this.root, `${segment(id)}.json`);
    return locked(file, this.state, signal, async () => {
      const result = await decide(await this.#read(file, signal));
      await unlink(file);
      return result;
    });
  }
}
