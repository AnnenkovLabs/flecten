import type { Mood } from "../contracts";
import type { Pose } from "./channels";

/** World yaws from the seat towards the things worth facing. */
export interface Bearings {
  user: number;
  laptop: number;
  scene: number;
  window: number;
  /** Arm elevation and forward swing when doing nothing, which depend on the shape. */
  relaxed: number;
  reach: number;
}

const rest = (target: Pose, relaxed: number, reach: number): void => {
  target.twist = target.pitch = target.roll = target.perk = 0;
  target.lidUp = target.lidLow = target.browRaise = target.browWorry = 0;
  target.smile = 0.55;
  target.open = target.round = target.shift = 0;
  target.squash = 1;
  target.rLift = target.lLift = relaxed;
  target.rReach = target.lReach = reach;
  target.rBend = target.lBend = 0;
  target.rCurl = target.lCurl = 0;
  target.rStretch = target.lStretch = 1;
  target.aside = 0;
};

/** Where each mood holds the body. `age` is seconds in this mood. */
export function moodPose(mood: Mood, age: number, at: Bearings, target: Pose): void {
  rest(target, at.relaxed, at.reach);
  switch (mood) {
    case "idle":
      target.facing = at.user * 0.75;
      // A slow shift of weight now and then, never on a beat.
      target.roll = Math.sin(age * 0.31) * Math.sin(age * 0.17) * 0.07;
      break;
    case "listening":
      // Leans in, crown pricked up, hands gathered in front.
      target.facing = at.user;
      target.pitch = 0.24;
      target.perk = 1;
      target.browRaise = 0.55;
      target.lidUp = -0.02;
      target.smile = 0.4;
      target.rReach = target.lReach = at.reach + 0.4;
      target.rBend = target.lBend = 0.45;
      break;
    case "thinking":
      target.facing = at.user * 0.7 - 0.12;
      target.pitch = -0.07;
      target.roll = 0.11;
      target.lidUp = 0.14;
      target.browRaise = 0.3;
      target.browWorry = 0.25;
      target.smile = 0.05;
      target.shift = 0.04;
      // The right hand to the chin.
      target.rLift = -0.95;
      target.rReach = 0.7;
      target.rBend = 0.5;
      target.rCurl = 0.55;
      target.rStretch = 1.08;
      break;
    case "working":
      target.facing = at.laptop;
      target.pitch = 0.22;
      target.lidUp = 0.2;
      target.browRaise = -0.25;
      target.browWorry = -0.45;
      target.smile = 0.18;
      // Hands down on the keys, well under the face.
      target.rLift = target.lLift = -0.85;
      target.rReach = target.lReach = 0.5;
      break;
    case "waiting":
      // The card held out to one side, watching the person: the star keeps its silhouette.
      target.facing = at.user;
      target.pitch = 0.06;
      target.roll = -0.07;
      target.browRaise = 0.85;
      target.browWorry = 0.3;
      target.smile = 0.5;
      target.round = age < 1.4 ? 0.85 : 0;
      target.rLift = 0.02;
      target.rReach = 0.35;
      target.rStretch = 1.1;
      break;
    case "showing":
      // Sits beside the scene, turned to it, one arm pointing.
      target.aside = 1;
      target.facing = at.scene * 0.66;
      target.pitch = 0.1;
      target.browRaise = 0.35;
      target.smile = 0.75;
      target.rLift = -0.22;
      target.rReach = 1.18;
      target.rBend = 0.05;
      target.rStretch = 1.18;
      target.lReach = 0.5;
      break;
    case "resting":
      // Turned to the window, settled low.
      target.facing = at.window;
      target.pitch = -0.02;
      target.roll = 0.05;
      target.lidUp = 0.36;
      target.smile = 0.35;

      break;
  }
}
