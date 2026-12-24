/** Every moving value of the teammate is a damped spring, so nothing ever starts or stops dead. */
const SPEC = {
  // [stiffness in rad/s, damping ratio, start]. Under 1 overshoots and follows through.
  facing: [4.6, 0.82, 0],
  twist: [8, 0.7, 0],
  pitch: [8.5, 0.55, 0],
  roll: [7, 0.55, 0],
  squash: [15, 0.32, 1],
  perk: [11, 0.42, 0],
  lookX: [22, 0.9, 0],
  lookY: [22, 0.9, 0],
  lidUp: [28, 1, 0],
  lidLow: [18, 1, 0],
  browRaise: [15, 0.6, 0],
  browWorry: [12, 0.8, 0],
  smile: [11, 0.8, 0.5],
  open: [34, 0.85, 0],
  round: [20, 0.85, 0],
  shift: [10, 1, 0],
  rLift: [11, 0.55, -0.4],
  rReach: [10, 0.62, 0.25],
  rBend: [12, 0.5, 0.2],
  rCurl: [12, 0.55, 0],
  rStretch: [13, 0.55, 1],
  lLift: [10, 0.55, -0.4],
  lReach: [9, 0.62, 0.25],
  lBend: [11, 0.5, 0.2],
  lCurl: [11, 0.55, 0],
  lStretch: [13, 0.55, 1],
  /** 0 behind the laptop, 1 at the left end of the table. */
  aside: [3.4, 0.86, 0],
} as const;

export type Channel = keyof typeof SPEC;
export type Pose = Record<Channel, number>;
export const CHANNELS = Object.keys(SPEC) as Channel[];

export function createSprings(): {
  value: Pose;
  target: Pose;
  velocity: Pose;
  step(dt: number): void;
} {
  const value = {} as Pose;
  const target = {} as Pose;
  const velocity = {} as Pose;
  for (const key of CHANNELS) {
    value[key] = target[key] = SPEC[key][2];
    velocity[key] = 0;
  }
  return {
    value,
    target,
    velocity,
    step(dt) {
      const steps = Math.max(1, Math.ceil(dt * 120));
      const h = dt / steps;
      for (const key of CHANNELS) {
        const [omega, zeta] = SPEC[key];
        for (let i = 0; i < steps; i++) {
          velocity[key] +=
            (omega * omega * (target[key] - value[key]) - 2 * zeta * omega * velocity[key]) * h;
          value[key] += velocity[key] * h;
        }
      }
    },
  };
}
