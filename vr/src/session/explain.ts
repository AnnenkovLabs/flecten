import type { Agent, Materials, Stage } from "../contracts";

interface Explanation {
  question: string;
  answer: string;
  description: string;
  materials: Materials;
  language: string;
}

const REPAIRS = 1;

/** Asks the agent to show the real things behind its answer, and lets it repair its own mistake once. */
export async function explain(
  agent: Agent,
  stage: Pick<Stage, "play" | "clear">,
  work: Explanation,
  signal: AbortSignal,
): Promise<void> {
  let previous: { code: string; error: string } | undefined;
  for (let attempt = 0; attempt <= REPAIRS && !signal.aborted; attempt++) {
    const id = crypto.randomUUID();
    // The model call lives on the computer: a dropped request there would go on spending tokens.
    const cancel = () => void agent.command("vr.cancel", { id }).catch(() => {});
    signal.addEventListener("abort", cancel, { once: true });
    const { scene } = await agent
      .command<{ scene: { code: string | null } }>(
        "vr.scene",
        {
          id,
          question: work.question,
          answer: work.answer,
          materials: work.description,
          language: work.language,
          previous,
        },
        signal,
      )
      .finally(() => signal.removeEventListener("abort", cancel));
    if (scene.code === null || signal.aborted) return;
    const result = await stage.play(scene.code, work.materials, signal);
    if (result.ok) return;
    previous = { code: scene.code, error: result.error };
  }
  // What the person heard stands on its own, so a scene that failed twice is left out.
  if (previous && !signal.aborted) stage.clear();
}
