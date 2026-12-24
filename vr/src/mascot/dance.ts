// Out in the night of a round: a bounce on every beat, turns of clapping and pumping, arms up to cheer.
import type { Pose } from "./channels";

/**
 * Lays the dance over the mood's pose. `beat` is the song position in beats, `joy` 0 to 1 how much
 * it is cheering. Returns how high off the snow it is, in body heights.
 */
export function dance(beat: number, joy: number, user: number, target: Pose): number {
  const phase = beat - Math.floor(beat);
  const hop = 4 * phase * (1 - phase);
  const landed = Math.exp(-phase * 9);
  const sway = Math.sin(beat * Math.PI);
  // Eight beats of pumping its arms, eight of clapping.
  const clapping = Math.floor(beat / 8) % 2 !== 0;
  target.facing = user + Math.sin(beat * Math.PI * 0.25) * 0.22;
  target.twist = sway * 0.22;
  target.roll = sway * 0.17;
  target.pitch = 0.05 + landed * 0.08;
  target.squash = 1 - 0.15 * landed + 0.07 * hop;
  target.smile = 1;
  target.lidLow = 0.45;
  target.browRaise = 0.6;
  target.open = Math.max(target.open, 0.2 + 0.25 * hop);
  if (clapping) {
    const together = Math.exp(-Math.min(phase, 1 - phase) * 7);
    target.rLift = target.lLift = -0.1;
    target.rReach = target.lReach = 0.55 + together * 0.95;
    target.rBend = target.lBend = 0.15 + together * 0.4;
  } else {
    target.rLift = 0.15 + sway * 0.85;
    target.lLift = 0.15 - sway * 0.85;
    target.rReach = target.lReach = 0.3;
    target.rCurl = sway * 0.4;
    target.lCurl = -sway * 0.4;
  }
  if (joy > 0) {
    target.rLift = target.lLift = 1.35 + Math.sin(beat * Math.PI * 4) * 0.2;
    target.rReach = target.lReach = 0.15;
    target.rStretch = target.lStretch = 1.2;
    target.open = 0.75;
    target.lidLow = 0.8;
    target.browRaise = 1;
  }
  return hop * (0.13 + 0.2 * joy);
}
