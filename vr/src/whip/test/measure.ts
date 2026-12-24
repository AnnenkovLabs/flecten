import type { Object3D } from "three";
import { createPose } from "../sim";
import { createEchoed, createPlain, type Model } from "./compare";
import { createHandScript, STILL, swingKeys } from "./hand";
import { poseFromGrip } from "./pose";
import { createRun } from "./run";
import { createTarget } from "./target";

/** Mean milliseconds per frame of one way of moving the tails, at rest, in a swing and in a hit. */
export function measure(
  audio: BaseAudioContext,
  surface: Object3D,
  surround: (model: Model) => void,
  mode: "plain30" | "plain90" | "echo30" | "echo90" | "product",
): Record<string, number> {
  const out: Record<string, number> = {};
  const pose = createPose();
  const trials = 6,
    frames = 72;
  const count = mode.endsWith("30") ? 30 : 90;
  const model =
    mode === "product"
      ? undefined
      : mode.startsWith("plain")
        ? createPlain(count)
        : createEchoed(count);
  // One whip for all trials, as in the product: each new one would leave another audio graph running.
  const run = model ? undefined : createRun({ surface, hit: () => {} }, audio, createTarget());
  for (const phase of ["rest", "swing", "hit"] as const) {
    let total = 0;
    for (let trial = -2; trial < trials; trial++) {
      const hand = createHandScript();
      let keys = [STILL, STILL];
      const move = (): void => {
        if (run) {
          run.step();
          return;
        }
        hand.frame.time += 1 / 72;
        hand.follow(keys, hand.frame.time - since);
        poseFromGrip(hand.right.grip, pose);
        surround(model!);
        // Without the teammate in reach for a plain swing through the air.
        if (phase === "swing") model!.world.used = 0;
        model!.step(1 / 72, pose);
      };
      let since = 0;
      model?.reset(createPose());
      if (run && phase !== "rest") {
        if (run.whip.held) run.ready();
        else run.take();
      }
      for (let i = 0; i < (phase === "rest" && run ? 2 : 110); i++) move();
      if (phase !== "rest") {
        keys = swingKeys(1);
        since = hand.frame.time;
        run?.swing(1);
        // Up to the forward stroke, then the part that is measured.
        for (let i = 0; i < 30; i++) move();
      }
      const start = performance.now();
      for (let i = 0; i < frames; i++) move();
      if (trial >= 0) total += performance.now() - start;
    }
    out[phase] = Math.round((total / trials / frames) * 1000) / 1000;
  }
  return out;
}
