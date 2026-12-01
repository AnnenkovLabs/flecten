import { LearningRig } from "./learning";
import {
  TWIN_FALLING_MS,
  TWIN_PLEADING_MS,
  TWIN_REVIVING_MS,
  type TwinPowerFrame,
  type TwinPowerPhase,
  twinFallFrame,
} from "./power";

export type TwinState = "idle" | "learning" | "ready" | "answer";
export type TwinEmotion = "calm" | "pleased" | "angry" | "furious" | "worried";
export type TwinPrivacy = "none" | "cover" | "peek";
export type TwinPose = Record<string, number | number[]>;

const clamp = (value: number, min: number, max: number) => Math.max(min, Math.min(max, value));

// Rest/learning/acceptance poses from v12 twinPose(1180/1370/1518/1660).
// Film timing is replaced by real input and product state; the original shader owns the geometry.
const poses: Record<TwinState, { smile: number; arms: number[]; tilt: number; tuft: number }> = {
  idle: { smile: 0.898, arms: [0, 0, 0, 0], tilt: 0.161, tuft: 0.09 },
  learning: { smile: 0.603, arms: [0, 0, 0, 0], tilt: 0.018, tuft: -0.2 },
  ready: { smile: 1.05, arms: [1.08, 1.01, 0.09, -0.025], tilt: 0.039, tuft: -0.283 },
  answer: { smile: 1, arms: [0.638, 0.511, 0.012, 0.012], tilt: 0.001, tuft: -0.15 },
};

/** Interruptible pose transitions, gaze and turntable in the trailer's own rig coordinates. */
export class TwinRig {
  state: TwinState = "idle";
  emotion: TwinEmotion = "calm";
  privacy: TwinPrivacy = "none";
  seated = false;
  #hovered = false;
  #hover = 0;
  #cover = [0, 0];
  #look = [0, 0];
  #lastPointer = -10;
  #yaw = 0;
  #turn = 0;
  #gaze = [0, 0];
  #anger = 0;
  #sadness = 0;
  #smile = poses.idle.smile;
  #arms = [...poses.idle.arms];
  #tilt = poses.idle.tilt;
  #tuft = poses.idle.tuft;
  #impulse = -10;
  #time = 0;
  #learning = new LearningRig();
  #powerPhase: TwinPowerPhase = "enabled";
  #powerPose: TwinPose | undefined;
  #reviveFrom: TwinPose | undefined;

  set(state: TwinState, emotion: TwinEmotion): void {
    if (state === this.state && emotion === this.emotion) return;
    if (state === "learning" && this.state !== "learning") this.#learning = new LearningRig();
    this.state = state;
    this.emotion = emotion;
  }

  setSeated(value: boolean): void {
    this.seated = value;
  }

  setHovered(value: boolean): void {
    this.#hovered = value;
  }

  setPrivacy(value: TwinPrivacy): void {
    this.privacy = value;
  }

  look(x: number, y: number): void {
    this.#look = [clamp(x, -1, 1), clamp(y, -1, 1)];
    if (x !== 0 || y !== 0) this.#lastPointer = this.#time;
  }

  turn(delta: number): void {
    this.#turn += delta;
  }

  reset(): void {
    this.#turn = 0;
    this.look(0, 0);
  }

  greet(): void {
    this.#impulse = this.#time;
  }

  frame(
    delta: number,
    still: boolean,
    learningFrame?: number,
    completionFrame?: number,
    powerFrame?: TwinPowerFrame,
  ): TwinPose {
    if (this.state === "learning" && learningFrame !== undefined)
      return this.#power(this.#learning.frame(learningFrame, completionFrame), powerFrame, still);
    const dt = clamp(delta, 0, 0.05);
    if (!still) this.#time += dt;
    const t = this.#time;
    const age = t - this.#impulse;
    const pulse = still || age > 1.5 ? 0 : Math.sin(age * 18) * Math.exp(-age * 4);
    const poke = still || age > 0.9 ? 0 : Math.sin(age * 16) * Math.exp(-age * 3.8);
    const anger = this.emotion === "furious" ? 1 : this.emotion === "angry" ? 0.7 : 0;
    const sadness = this.emotion === "worried" ? 0.78 : 0;
    const target = poses[this.state];
    const follow = still ? 1 : 1 - Math.exp(-dt * 12);
    const mix = (from: number, to: number) => from + (to - from) * follow;
    this.#anger = mix(this.#anger, anger);
    this.#sadness = mix(this.#sadness, sadness);
    this.#hover = mix(this.#hover, this.#hovered ? 1 : 0);
    const targetCover: [number, number] =
      this.privacy === "cover" ? [1, 1] : this.privacy === "peek" ? [1, 0.64] : [0, 0];
    this.#cover = [
      mix(this.#cover[0] ?? 0, targetCover[0]),
      mix(this.#cover[1] ?? 0, targetCover[1]),
    ];
    const cover = Math.max(this.#cover[0] ?? 0, this.#cover[1] ?? 0);
    const peeking = this.privacy === "peek" ? cover : 0;
    const fullyCovered = Math.min(this.#cover[0] ?? 0, this.#cover[1] ?? 0);
    const hover = this.seated && cover < 0.1 ? this.#hover : 0;
    const idleGlance =
      this.seated && !still && !this.#hovered && cover < 0.05 && t - this.#lastPointer > 2.8;
    const desiredLookX =
      this.privacy === "cover"
        ? 0
        : this.privacy === "peek"
          ? clamp((this.#look[0] ?? 0) * 0.45 - 0.18, -0.6, 0.4)
          : idleGlance
            ? Math.sin(t * 0.55) * 0.34 + Math.sin(t * 1.25) * 0.1
            : (this.#look[0] ?? 0);
    const desiredLookY =
      this.privacy === "cover"
        ? 0
        : this.privacy === "peek"
          ? clamp((this.#look[1] ?? 0) * 0.35 + 0.12, -0.35, 0.45)
          : idleGlance
            ? Math.sin(t * 0.42 - 0.8) * 0.24 - 0.08
            : (this.#look[1] ?? 0);
    const targetSmile =
      anger || sadness
        ? 0
        : this.emotion === "pleased"
          ? Math.max(target.smile, 1.08)
          : Math.min(1.08, target.smile + hover * 0.14);
    const baseTilt = anger
      ? hover * 0.04
      : sadness
        ? -0.07 + hover * 0.05
        : (this.seated ? 0.06 : target.tilt) + hover * 0.09;
    const targetTilt = baseTilt * (1 - cover) + (peeking ? 0.11 : 0.03 * fullyCovered);
    const targetTuft = sadness ? -0.3 + hover * 0.08 : target.tuft + hover * 0.12;
    this.#smile = mix(this.#smile, targetSmile);
    this.#tilt = mix(this.#tilt, targetTilt);
    this.#tuft = mix(this.#tuft, targetTuft);
    const targetYaw =
      this.privacy === "cover"
        ? 0
        : this.privacy === "peek"
          ? -0.1
          : this.#turn + desiredLookX * (this.seated ? 0.26 : 0.18);
    this.#yaw = mix(this.#yaw, targetYaw);
    this.#gaze = this.#gaze.map((value, index) =>
      mix(value, (index === 0 ? desiredLookX : desiredLookY) * 0.78),
    );
    const seatedRestArms = [0.08, 0.08, 0.42, 0.42];
    this.#arms = this.#arms.map((value, index) => {
      let armTarget =
        this.seated && this.state === "idle"
          ? (seatedRestArms[index] ?? 0)
          : (target.arms[index] ?? 0);
      if (anger) armTarget = index < 2 ? 0.16 : 0.45;
      else if (sadness) armTarget = index < 2 ? 0.14 : 0.34;
      if (hover > 0.01 && !anger) {
        if (index === 1) armTarget += hover * 0.24;
        if (index === 3) armTarget += hover * 0.2;
      }
      return mix(value, armTarget);
    });
    const breathing = still ? 0 : Math.sin(t * 2.3) * (this.seated ? 0.018 : 0.012);
    const blinkCycle = t % 6.4;
    const blink1 = Math.max(0, 1 - Math.abs(blinkCycle - 2.6) / 0.11);
    const blink2 = Math.max(0, 1 - Math.abs(blinkCycle - 5.75) / 0.095);
    const blink3 = Math.max(0, 1 - Math.abs(blinkCycle - 6.02) / 0.095);
    const blink = still ? 0 : Math.max(blink1, blink2, blink3);
    const learning = !still && this.state === "learning";
    const kickSpeed =
      (learning ? 3.5 : anger ? 3.6 : this.emotion === "pleased" ? 3.0 : sadness ? 1.5 : 2.15) +
      hover * 0.9;
    const kickAmp =
      (learning ? 0.17 : anger ? 0.15 : this.emotion === "pleased" ? 0.2 : sadness ? 0.06 : 0.13) +
      hover * 0.07;
    const feet = this.seated
      ? still
        ? [0.08, -0.06]
        : [
            Math.sin(t * kickSpeed) * kickAmp + poke * 0.24,
            Math.sin(t * kickSpeed + Math.PI * 0.92) * kickAmp - poke * 0.2,
          ]
      : [0, 0];
    const idleSway = this.seated && !still ? Math.sin(t * 1.15) * 0.022 : 0;
    const armBreath = this.seated && !still ? Math.sin(t * 2.3 + 0.6) * 0.045 : 0;
    const hoverWave = hover > 0.01 && !still && !anger ? Math.sin(t * 5.2) * 0.08 * hover : 0;
    const seatedPokeArm = this.seated ? Math.max(0, pulse) * 0.42 : 0;
    return this.#power(
      {
        uT: t,
        uFur: 1,
        uLimbs: 1,
        uSit: this.seated ? 1 : 0,
        uFeet: feet,
        uCam: this.seated ? [0, 0.82, 8.5] : [0, 0.95, 8.5],
        uTarget: this.seated ? [0, 0.1, 0] : [0, 0.35, 0],
        uEyes: 1,
        uBlink: Math.max(blink, this.#anger * 0.12),
        uSmile: this.#smile,
        uAnger: this.#anger,
        uSadness: this.#sadness,
        uTears: this.#sadness * 0.35,
        uLook: this.#gaze,
        uYaw: this.#yaw,
        uTilt: [
          this.#tilt + (this.#gaze[0] ?? 0) * 0.045,
          -(this.#gaze[1] ?? 0) * 0.11 + fullyCovered * 0.06,
        ],
        uCover: [...this.#cover],
        uArms: this.#arms.map(
          (value, index) =>
            value +
            (learning ? Math.max(0, Math.sin(t * 3 + index * 2)) * 0.16 : 0) +
            (index < 2 ? armBreath + seatedPokeArm + (index === 1 ? hoverWave : 0) : 0),
        ),
        uSquash: 1 + breathing - pulse * (this.seated ? 0.16 : 0.14) - this.#anger * 0.04,
        uLift: this.seated || still || age > 0.65 ? 0 : Math.sin((Math.PI * age) / 0.65) * 0.23,
        uTuft:
          this.#tuft + (still ? 0 : Math.sin(t * 1.55) * (this.seated ? 0.06 : 0.04)) - pulse * 0.2,
        uBend: [Math.sin(this.#yaw) * 0.028 + idleSway, breathing * 1.15, pulse * 0.035],
        uFlow: [-(this.#gaze[0] ?? 0) * 0.035, -pulse * 0.1, 0],
        uGlow: learning ? 0.12 + Math.sin(t * 2) * 0.08 : hover * 0.06,
        uRipple: [0, 0, 1, age < 1.5 && !still ? age : -1],
        uRipple2: [0, 0, 1, -1],
      },
      powerFrame,
      still,
    );
  }

  #power(base: TwinPose, power: TwinPowerFrame | undefined, still: boolean): TwinPose {
    const defaults = {
      uSit: 0,
      uFeet: [0, 0],
      uSadness: 0,
      uTears: 0,
      uGrey: 0,
      uHearts: 0,
      uHeartTime: 0,
      uFall: 0,
      uImpact: 0,
      uReach: [0, 0],
      uCover: [0, 0],
    };
    const phase = power?.phase ?? "enabled";
    if (phase === "enabled") {
      this.#powerPhase = phase;
      this.#powerPose = undefined;
      return { ...defaults, ...base };
    }
    const elapsed = Math.max(0, power?.elapsed ?? 0);
    const smooth = (value: number) => {
      const t = clamp(value, 0, 1);
      return t * t * (3 - 2 * t);
    };
    const plea = phase === "pleading" ? clamp(elapsed / (TWIN_PLEADING_MS / 1000), 0, 1) : 1;
    const tear = smooth(elapsed / 1.1);
    const weak = smooth((plea - 0.8125) / 0.1875);
    const reach = (0.25 + 0.75 * smooth(plea / 0.8125)) * (1 - weak * 0.24);
    const falling = phase === "falling" || phase === "disabled";
    const fallFrame = twinFallFrame(phase === "disabled" ? TWIN_FALLING_MS / 1000 : elapsed);
    const pitch = falling ? fallFrame.pitch : 0;
    const fall = clamp(pitch / 1.38, 0, 1);
    const impact = falling ? fallFrame.impact : 0;
    const contactAge = falling ? Math.max(0, fallFrame.contactAge) : 0;
    const brace = falling ? smooth((pitch - 0.45) / 0.45) * (1 - smooth(contactAge / 0.32)) : 0;
    const delayedAge = Math.max(0, contactAge - 0.1);
    const tuftFlop = falling ? (delayedAge / 0.08) * Math.exp(1 - delayedAge / 0.08) : 0;
    const sad: TwinPose = {
      ...base,
      ...defaults,
      uT: elapsed,
      uSadness: phase === "pleading" ? tear : 1,
      uTears: phase === "pleading" ? tear : 1 - smooth(contactAge / 0.65),
      uGrey: smooth(contactAge / 0.8),
      uFall: fall,
      uImpact: impact,
      uAnger: 0,
      uSmile: 0,
      uYaw: 0,
      uLook: [0, 0.28 * (1 - fall)],
      uTilt: [phase === "pleading" ? -0.04 - weak * 0.035 : -0.075 - fall * 0.005, pitch],
      uEyes: 1 + 0.15 * (1 - fall),
      uBlink: clamp(fall * 0.8 + impact * 0.4, 0, 1),
      uArms: [
        0.16 + brace * 0.18,
        0.4 - weak * 0.08 + brace * 0.12 - impact * 0.08,
        0.18 + brace * 0.65,
        1.65 - weak * 0.18 + brace * 0.12 - impact * 0.2,
      ],
      uReach: [0.12 + brace * 0.12, reach + brace * 0.12],
      uSquash: 1 - weak * 0.035 - fall * 0.04 - impact * 0.03,
      uLift: 1 - Math.cos(pitch),
      uBend: [
        0,
        phase === "pleading"
          ? 0.08 + reach * 0.08
          : phase === "falling"
            ? 0.1408 * (1 - smooth(elapsed / 0.5))
            : 0,
        0,
      ],
      uFlow: [0, -0.05 + impact * 0.1, -impact * 0.12],
      uTuft: -0.32 - weak * 0.12 + (falling ? fallFrame.velocity * 0.025 : 0) - tuftFlop * 0.12,
      uGlow: 0,
      uRipple: [
        0,
        0,
        1,
        phase === "falling" && fallFrame.contactAge >= 0 ? fallFrame.contactAge : -1,
      ],
      uRipple2: [0, 0, 1, -1],
    };
    if (phase === "reviving") {
      if (this.#powerPhase !== "reviving")
        this.#reviveFrom = this.#powerPose ?? {
          ...sad,
          uFall: 1,
          uGrey: 1,
          uTilt: [-0.08, 1.38],
          uLift: 1 - Math.cos(1.38),
        };
      const progress = still ? 1 : smooth(elapsed / ((TWIN_REVIVING_MS / 1000) * 0.72));
      const source = this.#reviveFrom ?? sad;
      const happy: TwinPose = {
        ...base,
        ...defaults,
        uT: elapsed,
        uYaw: 0,
        uLook: [0, 0.08],
        uAnger: 0,
        uSmile: 1.05,
        uArms: [0.86, 0.86, 0.22, 0.22],
        uTilt: [0.04, 0],
        uTuft: 0.1,
        uSquash: 1,
        uLift: 0,
        uBend: [0, 0, 0],
        uFlow: [0, 0, 0],
      };
      for (const [name, target] of Object.entries(happy)) {
        const from = source[name];
        if (typeof target === "number" && typeof from === "number")
          sad[name] = from + (target - from) * progress;
        else if (Array.isArray(target) && Array.isArray(from))
          sad[name] = target.map((v, i) => (from[i] ?? v) + (v - (from[i] ?? v)) * progress);
      }
      sad.uHearts = still ? 0.85 : smooth(elapsed / 0.45) * (1 - smooth((elapsed - 2.6) / 0.6));
      sad.uHeartTime = still ? 1.2 : elapsed;
    }
    this.#powerPhase = phase;
    this.#powerPose = sad;
    return sad;
  }
}
