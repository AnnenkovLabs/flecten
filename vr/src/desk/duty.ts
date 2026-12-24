import type { AgentEvent, RoundResult } from "../contracts";

const KINDS: ReadonlyArray<RoundResult["kind"]> = ["blades", "toss", "squats"];
/** Work shorter than this is over before anyone has stood up. */
const WAIT = 6;
/** To drink and to look at the work, also after stopping a round. */
const REST = 25;

export type Phase = Extract<AgentEvent, { type: "phase" }>["phase"];

export interface Duty {
  /** Once a frame. `free`: nothing else needs the person's hands or words. */
  update(dt: number, phase: Phase, free: boolean): void;
  /** A round began, by itself or chosen. */
  played(): void;
}

/** While the agent works, the person moves: round after round, each time another one, with a rest between. */
export function createDuty(start: (kind: RoundResult["kind"], first: boolean) => void): Duty {
  let turn = 0;
  let waited = 0;
  let rested = true;
  return {
    update(dt, phase, free) {
      if (phase === "idle") {
        waited = 0;
        rested = true;
        return;
      }
      if (phase !== "working" || !free) return;
      waited += dt;
      if (waited < (rested ? WAIT : REST)) return;
      waited = 0;
      start(KINDS[turn % KINDS.length]!, rested);
    },
    played() {
      turn++;
      waited = 0;
      rested = false;
    },
  };
}
