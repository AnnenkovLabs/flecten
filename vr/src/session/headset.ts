import { Euler, Quaternion, Vector3, type WebGLRenderer } from "three";
import { CHAIR_Z } from "../room/layout";

export interface Point {
  x: number;
  z: number;
}

export interface Headset {
  enter(): Promise<void>;
  /** Once a frame while presenting: moves the world around the person as asked, or after a recentre. */
  update(frame: XRFrame): void;
  /** For a round: from the next frame the person stands at the origin and looks along -z, wherever they are. */
  stand(): void;
  /** After a round: the room is back where it was before it. */
  sit(): void;
  /** Walking: the person goes this far over the floor, with the next frame. */
  move(dx: number, dz: number): void;
  /** The person turns round their own head by this much, to the left when positive. */
  turn(yaw: number): void;
  /**
   * The person sits at the chair again, facing the table. With `keepFacing` the world is not turned to
   * where they look just now: ahead stays where it was when they last sat down or recentred.
   */
  home(keepFacing?: boolean): void;
  /** The head over the floor and where it looks, as of the next frame. */
  readonly head: Readonly<Point & { yaw: number }>;
  /** The free floor drawn by the person, in the coordinates of the moment. */
  playArea(): ReadonlyArray<Point> | undefined;
}

const FEATURES = ["local-floor", "bounded-floor", "hand-tracking"];
/** A sofa or a bed leaves the eyes too low for the table: between these heights they are lifted to the upper one. */
const LOW = 0.7;
const SEATED = 1.2;

/** Where the room's origin is in the headset's own floor space, and how it is turned. */
interface Offset extends Point {
  y: number;
  yaw: number;
}

/** The WebXR session: comfort settings, where the person is in the room and how much floor is free. */
export function createHeadset(renderer: WebGLRenderer): Headset {
  let base: XRReferenceSpace | undefined;
  let bounded: XRBoundedReferenceSpace | undefined;
  /** Where the person is put on the next frame with a pose. */
  let wanted: "chair" | "seat" | "floor" | "back" | undefined;
  /** Which way the headset looked when the person last sat down. */
  let facing: number | undefined;
  let standing = false;
  const at: Offset = { x: 0, y: 0, z: 0, yaw: 0 };
  /** The room as it was before a round; gone when the headset was recentred meanwhile. */
  let before: Offset | undefined;
  const walked = { dx: 0, dz: 0, turn: 0 };
  const head = { x: 0, z: 0, yaw: 0 };
  /** The play area as the headset has it, and in the room. */
  let drawn: Point[] = [];
  let outline: Point[] | undefined;
  const turn = new Quaternion();
  const euler = new Euler();
  const up = new Vector3(0, 1, 0);
  const corner = new Vector3();

  const measure = (frame: XRFrame, space: XRReferenceSpace): void => {
    const place = bounded && frame.getPose(bounded, space)?.transform;
    // Some browsers grant the space without an outline.
    if (!place || !bounded?.boundsGeometry) return;
    turn.copy(place.orientation as unknown as Quaternion);
    drawn = Array.from(bounded.boundsGeometry, (point) => {
      corner.set(point.x, 0, point.z).applyQuaternion(turn);
      return { x: corner.x + place.position.x, z: corner.z + place.position.z };
    });
    outline = drawn.map(() => ({ x: 0, z: 0 }));
  };

  const apply = (): void => {
    turn.setFromAxisAngle(up, at.yaw);
    renderer.xr.setReferenceSpace(
      base!.getOffsetReferenceSpace(new XRRigidTransform({ x: at.x, y: at.y, z: at.z }, turn)),
    );
    if (!outline) return;
    const c = Math.cos(at.yaw);
    const s = Math.sin(at.yaw);
    for (let i = 0; i < drawn.length; i++) {
      const dx = drawn[i]!.x - at.x;
      const dz = drawn[i]!.z - at.z;
      outline[i]!.x = dx * c - dz * s;
      outline[i]!.z = dx * s + dz * c;
    }
  };

  /** Turns and shifts the room so that the head at `pose` is over (x, z) of it. */
  const put = (pose: XRRigidTransform, x: number, z: number, yaw: number): void => {
    at.yaw = yaw;
    at.x = pose.position.x - (x * Math.cos(yaw) + z * Math.sin(yaw));
    at.z = pose.position.z - (z * Math.cos(yaw) - x * Math.sin(yaw));
  };

  /** Where the head is in the room, from where the headset has it. */
  const locate = (pose: XRRigidTransform, looking: number): void => {
    const dx = pose.position.x - at.x;
    const dz = pose.position.z - at.z;
    head.x = dx * Math.cos(at.yaw) - dz * Math.sin(at.yaw);
    head.z = dx * Math.sin(at.yaw) + dz * Math.cos(at.yaw);
    head.yaw = looking - at.yaw;
  };

  return {
    async enter() {
      const session = await navigator.xr!.requestSession("immersive-vr", {
        optionalFeatures: FEATURES,
      });
      // Quest 2: hold 72 rather than miss 90. Not awaited: the headset may answer only after the first frame.
      if (session.supportedFrameRates?.includes(72))
        void session.updateTargetFrameRate(72).catch(() => {});
      renderer.xr.setReferenceSpaceType("local-floor");
      await renderer.xr.setSession(session);
      base = renderer.xr.getReferenceSpace() ?? undefined;
      base?.addEventListener("reset", () => {
        before = undefined;
        wanted = standing ? "floor" : "chair";
      });
      standing = false;
      before = undefined;
      wanted = "chair";
      outline = undefined;
      // Someone without a drawn play area simply has none.
      bounded = (await session.requestReferenceSpace("bounded-floor").catch(() => undefined)) as
        | XRBoundedReferenceSpace
        | undefined;
      wanted = "chair";
    },
    stand() {
      if (!standing) before = { ...at };
      standing = true;
      wanted = "floor";
    },
    sit() {
      if (!standing) return;
      standing = false;
      wanted = before ? "back" : "chair";
    },
    move(dx, dz) {
      walked.dx += dx;
      walked.dz += dz;
    },
    turn(yaw) {
      walked.turn += yaw;
    },
    home(keepFacing) {
      // A sitting that has not happened yet still has to find which way is ahead.
      if (!standing && wanted !== "chair") wanted = keepFacing ? "seat" : "chair";
    },
    head,
    update(frame) {
      const pose = base && frame.getViewerPose(base)?.transform;
      if (!pose) return;
      euler.setFromQuaternion(turn.copy(pose.orientation as unknown as Quaternion), "YXZ");
      const looking = euler.y;
      if (wanted) {
        if (wanted === "back") Object.assign(at, before);
        else {
          const sitting = wanted !== "floor";
          const yaw = wanted === "seat" ? (facing ?? looking) : looking;
          if (wanted === "chair") facing = looking;
          // The chair is `CHAIR_Z` behind the origin, whichever way the person looks.
          put(pose, 0, sitting ? CHAIR_Z : 0, yaw);
          // Rounds measure real heights, so only the chair lifts.
          const low = sitting && pose.position.y >= LOW && pose.position.y < SEATED;
          at.y = low ? pose.position.y - SEATED : 0;
          measure(frame, base!);
        }
        if (wanted !== "floor") before = undefined;
        wanted = undefined;
        apply();
      } else if (!standing && (walked.dx || walked.dz || walked.turn)) {
        locate(pose, looking);
        put(pose, head.x + walked.dx, head.z + walked.dz, at.yaw - walked.turn);
        apply();
      }
      walked.dx = walked.dz = walked.turn = 0;
      locate(pose, looking);
    },
    playArea: () => outline,
  };
}
