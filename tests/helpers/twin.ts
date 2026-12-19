import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { TwinDecision } from "../../shared/twin";
import { TwinAgents } from "../../src/app/twin-agent";
import type { InferenceTarget } from "../../src/twin/inference";
import { twinWorkspace } from "../../src/twin/workspace";

/** One look by a fresh Twin agent at `cwd`, with its own desk and no network. */
export async function twinLook(
  target: InferenceTarget,
  message: string,
  signal: AbortSignal,
  cwd?: string,
): Promise<TwinDecision> {
  const desk = await mkdtemp(join(tmpdir(), "twin-desk-"));
  const agents = new TwinAgents();
  try {
    return await agents.look(
      "chat",
      target,
      twinWorkspace({ cwd: cwd ?? desk, desk: join(desk, "desk"), network: false }),
      message,
      signal,
    );
  } finally {
    await agents.dispose();
    await rm(desk, { recursive: true, force: true });
  }
}

/** A learning reply in the current shape, around the parts a test cares about. */
export function learned(fields: Record<string, unknown>): Record<string, unknown> {
  return {
    layer: "case",
    type: "",
    subtype: "",
    reaction: "like",
    strength: 2,
    voice: "",
    summary: "Summary",
    content: "Content",
    appliesWhen: "Situation",
    before: "",
    after: "",
    basis: [],
    contradicts: [],
    ...fields,
  };
}
