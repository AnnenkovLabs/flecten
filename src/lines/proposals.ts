import { mkdir, rename, rm } from "node:fs/promises";
import { homedir } from "node:os";
import { join } from "node:path";
import { z } from "zod";
import { LinesLineIdSchema } from "../../shared/lines";
import { atomicWrite } from "../util/atomic";
import type { Ledger } from "./ledger";

export const Proposal = z.object({
  name: LinesLineIdSchema,
  description: z.string().min(1),
  body: z.string().min(1),
});
export async function propose(
  book: Ledger,
  { name, description, body }: z.infer<typeof Proposal>,
  signal: AbortSignal,
) {
  await atomicWrite(
    join(book.files.root, "proposals", name, "SKILL.md"),
    "---\n" + Bun.YAML.stringify({ name, description }).trimEnd() + "\n---\n" + body,
    0o600,
    signal,
  );
  book.channels.proposals = book.channels.proposals.filter((p) => p.name !== name);
  book.channels.proposals.push({ name, description });
  await book.save("channels");
  return "The person will see the proposed skill.";
}

export async function resolveSkill(book: Ledger, name: string, approve: boolean) {
  const path = join(book.files.root, "proposals", LinesLineIdSchema.parse(name));
  if (approve) {
    const folder = join(homedir(), ".flecten", "skills");
    await mkdir(folder, { recursive: true });
    await rename(path, join(folder, name));
  } else await rm(path, { recursive: true });
  book.channels.proposals = book.channels.proposals.filter((p) => p.name !== name);
  await book.save("channels");
}
