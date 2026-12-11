export interface Point {
  x: number;
  y: number;
}

export interface RectBox {
  left: number;
  top: number;
  width: number;
  height: number;
}

export interface CardDropTarget {
  columnId: string;
  beforeCardId?: string;
}

export interface DropSlotCard {
  id: string;
  midY: number;
}

export interface CardPhysicsState {
  x: number;
  y: number;
  targetX: number;
  targetY: number;
  vx: number;
  vy: number;
  angle: number;
  angularVelocity: number;
  tiltX: number;
  tiltY: number;
  scale: number;
  scaleVelocity: number;
  lift: number;
  pivotX: number;
  pivotY: number;
  gravityAngle: number;
  hangBias: number;
}

const TARGET_SCALE = 1.04;
const MAX_ANGLE = 19;
const MAX_VELOCITY = 3400;
const MAX_ACCEL = 24000;
const PENDULUM_STIFFNESS = 185;
const PENDULUM_DAMPING = 9.2;
const SCALE_STIFFNESS = 320;
const SCALE_DAMPING = 21;

export function clamp(value: number, min: number, max: number): number {
  if (value < min) return min;
  if (value > max) return max;
  return value;
}

function lerp(from: number, to: number, alpha: number): number {
  return from + (to - from) * alpha;
}

export function createCardPhysics(
  rect: RectBox,
  pointer: Point,
  reducedMotion = false,
): CardPhysicsState {
  const maxPivotX = Math.max(8, rect.width - 8);
  const maxPivotY = Math.max(8, rect.height - 8);
  const pivotX = clamp(pointer.x - rect.left, 8, maxPivotX);
  const pivotY = clamp(pointer.y - rect.top, 8, maxPivotY);

  const halfW = Math.max(1, rect.width * 0.5);
  const halfH = Math.max(1, rect.height * 0.5);
  const normX = clamp((pivotX - halfW) / halfW, -1, 1);
  const normY = clamp((halfH - pivotY) / halfH, -1, 1);

  const hangBias = 0.62 + 0.38 * clamp(normY, -0.5, 1);
  const gravityAngle = reducedMotion ? 0 : clamp(-normX * 4.2, -4.2, 4.2);

  return {
    x: rect.left,
    y: rect.top,
    targetX: rect.left,
    targetY: rect.top,
    vx: 0,
    vy: 0,
    angle: 0,
    angularVelocity: reducedMotion ? 0 : -normX * 95,
    tiltX: 0,
    tiltY: 0,
    scale: 1,
    scaleVelocity: reducedMotion ? 0 : 0.85,
    lift: reducedMotion ? 1 : 0,
    pivotX,
    pivotY,
    gravityAngle,
    hangBias,
  };
}

export function stepCardPhysics(
  state: CardPhysicsState,
  pointer: Point,
  dtSeconds: number,
  reducedMotion = false,
): CardPhysicsState {
  const dt = clamp(dtSeconds, 0.001, 0.05);
  const targetX = pointer.x - state.pivotX;
  const targetY = pointer.y - state.pivotY;

  if (reducedMotion) {
    return {
      ...state,
      x: targetX,
      y: targetY,
      targetX,
      targetY,
      vx: 0,
      vy: 0,
      angle: 0,
      angularVelocity: 0,
      tiltX: 0,
      tiltY: 0,
      scale: 1,
      scaleVelocity: 0,
      lift: 1,
    };
  }

  const posBlend = 1 - Math.exp(-42 * dt);
  const x = lerp(state.x, targetX, posBlend);
  const y = lerp(state.y, targetY, posBlend);

  const rawVx = clamp((targetX - state.targetX) / dt, -MAX_VELOCITY, MAX_VELOCITY);
  const rawVy = clamp((targetY - state.targetY) / dt, -MAX_VELOCITY, MAX_VELOCITY);
  const velBlend = 1 - Math.exp(-20 * dt);
  const vx = lerp(state.vx, rawVx, velBlend);
  const vy = lerp(state.vy, rawVy, velBlend);
  const ax = clamp((vx - state.vx) / dt, -MAX_ACCEL, MAX_ACCEL);

  const eqAngle = state.gravityAngle + clamp(vx * 0.0075 * state.hangBias, -14, 14);
  const inertiaAccel = ax * 0.014 * state.hangBias;
  const steps = dt > 0.02 ? 2 : 1;
  const subDt = dt / steps;

  let angle = state.angle;
  let angVel = state.angularVelocity;
  let scale = state.scale;
  let scaleVel = state.scaleVelocity;

  for (let i = 0; i < steps; i += 1) {
    const springAccel = (eqAngle - angle) * PENDULUM_STIFFNESS - angVel * PENDULUM_DAMPING;
    angVel += (springAccel + inertiaAccel) * subDt;
    const nextAngle = angle + angVel * subDt;
    if (nextAngle > MAX_ANGLE || nextAngle < -MAX_ANGLE) {
      angle = clamp(nextAngle, -MAX_ANGLE, MAX_ANGLE);
      angVel *= 0.35;
    } else {
      angle = nextAngle;
    }

    const scaleAccel = (TARGET_SCALE - scale) * SCALE_STIFFNESS - scaleVel * SCALE_DAMPING;
    scaleVel += scaleAccel * subDt;
    scale = clamp(scale + scaleVel * subDt, 0.96, 1.09);
  }

  const tiltBlend = 1 - Math.exp(-15 * dt);
  const tiltX = lerp(state.tiltX, clamp(-vy * 0.0042, -7.5, 7.5), tiltBlend);
  const tiltY = lerp(state.tiltY, clamp(vx * 0.0036, -6.5, 6.5), tiltBlend);
  const lift = lerp(state.lift, 1, 1 - Math.exp(-18 * dt));

  return {
    ...state,
    x,
    y,
    targetX,
    targetY,
    vx,
    vy,
    angle,
    angularVelocity: angVel,
    tiltX,
    tiltY,
    scale,
    scaleVelocity: scaleVel,
    lift,
  };
}

export function cardPhysicsStyle(state: CardPhysicsState): string {
  const shadowX = (-state.angle * 0.65 - state.tiltY * 0.5).toFixed(1);
  const shadowY = (10 + state.lift * 16 + Math.abs(state.angle) * 0.35).toFixed(1);
  const shadowBlur = (16 + state.lift * 26).toFixed(1);
  const sheenX = clamp(50 + state.angle * 2.2, 12, 88).toFixed(1);
  const sheenY = clamp(24 - state.tiltX * 1.8, 8, 48).toFixed(1);
  const transform = [
    `translate3d(${state.x.toFixed(2)}px, ${state.y.toFixed(2)}px, 0)`,
    "perspective(900px)",
    `rotateX(${state.tiltX.toFixed(2)}deg)`,
    `rotateY(${state.tiltY.toFixed(2)}deg)`,
    `rotateZ(${state.angle.toFixed(2)}deg)`,
    `scale(${state.scale.toFixed(4)})`,
  ].join(" ");
  return [
    `transform: ${transform};`,
    `transform-origin: ${state.pivotX.toFixed(1)}px ${state.pivotY.toFixed(1)}px;`,
    `--kb-shadow-x: ${shadowX}px;`,
    `--kb-shadow-y: ${shadowY}px;`,
    `--kb-shadow-blur: ${shadowBlur}px;`,
    `--kb-sheen-x: ${sheenX}%;`,
    `--kb-sheen-y: ${sheenY}%;`,
  ].join(" ");
}

export function resolveDropSlot(
  columnId: string,
  cards: readonly DropSlotCard[],
  pointerY: number,
  draggedCardId: string,
): CardDropTarget {
  for (const card of cards) {
    if (card.id === draggedCardId) continue;
    if (pointerY < card.midY) return { columnId, beforeCardId: card.id };
  }
  return { columnId };
}
