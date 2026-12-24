import {
  Matrix4,
  type Object3D,
  type Quaternion,
  Vector3,
  type WebGLRenderer,
  type XRHandSpace,
} from "three";
import type { Hand } from "../contracts";
import { createGloves } from "./glove";
import { clearGuard, controllerPose, fistPose, mix, trackedPose } from "./poses";
import { createPose } from "./rig";

const JOINTS: XRHandJoint[] = [
  "wrist",
  "thumb-metacarpal",
  "thumb-phalanx-proximal",
  "thumb-phalanx-distal",
  "thumb-tip",
  ...(["index", "middle", "ring", "pinky"] as const).flatMap((finger): XRHandJoint[] => [
    `${finger}-finger-metacarpal`,
    `${finger}-finger-phalanx-proximal`,
    `${finger}-finger-phalanx-intermediate`,
    `${finger}-finger-phalanx-distal`,
    `${finger}-finger-tip`,
  ]),
];
/** Where each controller's fingertip presses, in its ray's space; left first. */
const PRESS = [new Vector3(-0.008, 0.006, -0.09), new Vector3(0.008, 0.006, -0.09)] as const;
const THUMB_TIP = 4;
const INDEX_TIP = 9;

export const createHand = (): Hand => ({
  active: false,
  kind: "controller",
  grip: new Matrix4(),
  ray: new Matrix4(),
  tip: new Vector3(),
  previousTip: new Vector3(),
  squeeze: 0,
  grab: 0,
  primary: false,
  secondary: false,
  stick: { x: 0, y: 0 },
  stickDown: false,
  haptic() {},
});

type Actuator = { pulse(value: number, ms: number): void };

/**
 * Controllers and tracked bare hands as `Hand`s, left first. Ask for the `hand-tracking`
 * optional feature when requesting the session; a pinch counts as a squeeze.
 */
export function createHands(
  renderer: WebGLRenderer,
  scene: Object3D,
): {
  hands: readonly [Hand, Hand];
  update(): void;
  /**
   * Call every frame after `update` while that side holds something whose handle runs through the grip
   * along `turn`'s -z: the glove on the controller closes round it. A tracked bare hand keeps its own pose.
   */
  holding(side: 0 | 1, turn: Quaternion | undefined): void;
} {
  const hands: [Hand, Hand] = [createHand(), createHand()];
  const gloves = createGloves();
  const axis = new Vector3();
  const inverse = new Matrix4();
  /** Per side: the pose on screen, the closed one, and how far the hand has gone from open to closed. */
  const drawn = [0, 1].map(() => ({
    pose: createPose(),
    fist: createPose(),
    /** Where the held handle points, in the grip's own space. */
    thumbEnd: new Vector3(0, 0, -1),
    held: false,
    closed: 0,
    squeeze: 0,
    grab: 0,
  }));
  let before = 0;
  const slots = [0, 1].map((i) => {
    const slot = {
      ray: renderer.xr.getController(i),
      grip: renderer.xr.getControllerGrip(i),
      hand: renderer.xr.getHand(i) as XRHandSpace,
      source: undefined as XRInputSource | undefined,
    };
    scene.add(slot.ray, slot.grip, slot.hand);
    slot.ray.addEventListener("connected", (event) => (slot.source = event.data));
    slot.ray.addEventListener("disconnected", () => (slot.source = undefined));
    return slot;
  });
  for (const glove of gloves) {
    glove.mesh.visible = false;
    scene.add(glove.mesh);
  }
  hands.forEach((hand, side) => {
    hand.haptic = (strength, ms) => {
      const source = slots.find(
        (one) => one.source?.handedness === (side === 0 ? "left" : "right"),
      )?.source;
      (
        source?.gamepad as { hapticActuators?: Actuator[] } | undefined
      )?.hapticActuators?.[0]?.pulse(strength, ms);
    };
  });
  const joints: Array<Object3D | undefined> = new Array(25);

  /** The controller's glove: between the open hand and the fist. */
  const wear = (side: 0 | 1): void => {
    const hand = hands[side];
    const state = drawn[side]!;
    controllerPose(state.pose, side, hand.ray, hand.grip, PRESS[side], state.squeeze, state.grab);
    if (state.closed > 0) {
      axis.copy(state.thumbEnd).transformDirection(hand.grip);
      fistPose(state.fist, side, hand.ray, hand.grip, axis);
      mix(state.pose, state.fist, state.closed * state.closed * (3 - 2 * state.closed));
      clearGuard(state.pose, hand.grip, axis, 0.1 - 0.065 * Math.min(1, state.closed * 3));
    }
    gloves[side].set(state.pose);
  };

  return {
    hands,
    holding(side, turn) {
      const state = drawn[side]!;
      const hand = hands[side];
      state.held = turn !== undefined;
      if (!turn || !hand.active || hand.kind !== "controller") return;
      state.thumbEnd
        .set(0, 0, -1)
        .applyQuaternion(turn)
        .transformDirection(inverse.copy(hand.grip).invert());
      if (state.closed > 0) wear(side);
    },
    update() {
      const now = performance.now();
      const dt = Math.min((now - before) / 1000, 0.05);
      before = now;
      hands[0].active = hands[1].active = false;
      for (const hand of hands) hand.stick.x = hand.stick.y = 0;
      for (const glove of gloves) glove.mesh.visible = false;
      for (const slot of slots) {
        const { source } = slot;
        if (!source || source.handedness === "none" || !renderer.xr.isPresenting) continue;
        const side = source.handedness === "left" ? 0 : 1;
        const hand = hands[side];
        const state = drawn[side]!;
        // three has this frame's pose, but sets world matrices only when it renders: read before that, they
        // are a frame old, and a fast blade trails the hand by a hand's width.
        slot.ray.updateMatrixWorld();
        slot.grip.updateMatrixWorld();
        slot.hand.updateMatrixWorld();
        hand.previousTip.copy(hand.tip);
        hand.ray.copy(slot.ray.matrixWorld);
        if (source.hand) {
          for (let i = 0; i < 25; i++) joints[i] = slot.hand.joints[JOINTS[i]!];
          const index = joints[INDEX_TIP];
          const thumb = joints[THUMB_TIP];
          if (!slot.hand.visible || !index?.visible || !thumb) continue;
          hand.kind = "hand";
          hand.tip.setFromMatrixPosition(index.matrixWorld);
          hand.grip.copy(joints[0]!.matrixWorld);
          hand.squeeze = Math.min(
            1,
            Math.max(0, (0.045 - index.position.distanceTo(thumb.position)) / 0.03),
          );
          hand.grab = hand.squeeze;
          hand.primary = hand.secondary = hand.stickDown = false;
          hand.stick.x = hand.stick.y = 0;
          const size = trackedPose(state.pose, joints);
          gloves[side].set(state.pose, size);
        } else {
          if (!slot.grip.visible) continue;
          hand.kind = "controller";
          hand.grip.copy(slot.grip.matrixWorld);
          hand.tip.copy(PRESS[side]).applyMatrix4(hand.ray);
          const pad = source.gamepad;
          hand.squeeze = pad?.buttons[0]?.value ?? 0;
          hand.grab = Math.max(hand.squeeze, pad?.buttons[1]?.value ?? 0);
          hand.primary = pad?.buttons[4]?.pressed ?? false;
          hand.secondary = pad?.buttons[5]?.pressed ?? false;
          hand.stick.x = pad?.axes[2] ?? 0;
          hand.stick.y = pad?.axes[3] ?? 0;
          hand.stickDown = pad?.buttons[3]?.pressed ?? false;
          const ease = Math.min(1, dt / 0.04);
          state.squeeze += (hand.squeeze - state.squeeze) * ease;
          state.grab += (hand.grab - state.grab) * ease;
          state.closed = Math.max(0, Math.min(1, state.closed + (state.held ? dt : -dt) / 0.1));
          wear(side);
        }
        hand.active = true;
        gloves[side].mesh.visible = true;
      }
    },
  };
}
