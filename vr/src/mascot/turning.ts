/** The teammate on the table is turned by hand like a figure: hold it with the laser or a pinch and pull aside. */
import { type Group, Matrix4, Sphere, Vector3 } from "three";
import type { Hand, Touchable } from "../contracts";

const UP = new Vector3(0, 1, 0);
/** The ball the hand takes hold of: its middle above the feet and its radius. */
const MIDDLE = 0.21;
const RADIUS = 0.19;
/** Metres from the axis to where it is held: pulling this far turns it by one radian. */
const LEVER = 0.13;

/** `turn` gets the radians it was pulled round, `standing` tells whether it can be taken hold of. */
export function createTurning(
  root: Group,
  standing: () => boolean,
  turn: (angle: number) => void,
): Touchable {
  const ball = new Sphere(new Vector3(), RADIUS);
  const at = new Vector3();
  const from = new Vector3();
  const right = new Vector3();
  const last = new Vector3();
  const ray = new Matrix4();
  let holder: Hand | undefined;
  let distance = 0;

  /** Where the hand points, as far away as it took hold. */
  const held = (hand: Hand): Vector3 => {
    ray.copy(hand.ray);
    return at.set(0, 0, -distance).applyMatrix4(ray);
  };
  return {
    object: root,
    cast(raycaster) {
      if (!standing()) return undefined;
      root.getWorldPosition(ball.center).y += MIDDLE;
      return raycaster.ray.intersectSphere(ball, at)?.distanceTo(raycaster.ray.origin);
    },
    press(hand, where) {
      holder = hand;
      distance = from.setFromMatrixPosition(hand.ray).distanceTo(where);
      last.copy(held(hand));
      hand.haptic(0.3, 15);
    },
    hold(hand) {
      if (hand !== holder || !standing()) return;
      from.setFromMatrixPosition(hand.ray);
      right.copy(ball.center).sub(from).cross(UP).normalize();
      held(hand);
      turn(right.dot(last.sub(at).negate()) / LEVER);
      last.copy(at);
    },
    release() {
      holder = undefined;
    },
  };
}
