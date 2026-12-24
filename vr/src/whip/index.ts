import { Group, type Mesh, type Object3D, Quaternion, Vector3 } from "three";
import type { Frame, Mate } from "../contracts";
import { LAPTOP, MUG, TABLE } from "../room/layout";
import { createBundle } from "./bundle";
import { createGesture } from "./gesture";
import { createHandle } from "./handle";
import { createHold } from "./hold";
import { createShadow, placeShadow } from "./rest";
import { createSkin } from "./skin";
import { createSound } from "./sound";
import { createStrikes } from "./strike";
import { createUnlock } from "./unlock";
import { createWorld } from "./world";

/** What stands on the table in the tails' way, one ball each: across, towards the person, height, size. */
const ON_TABLE = [
  [MUG.x - TABLE.x, MUG.z - TABLE.z, 0.05, 0.06],
  [LAPTOP.x - TABLE.x, LAPTOP.z + 0.035 - TABLE.z, 0.05, 0.115],
] as const;

export interface Whip {
  group: Group;
  /** A secret of the room was triggered. */
  found(id: string): void;
  /** `busy` during a round or while a card is open: it cannot be taken, and a held one goes back. */
  update(frame: Frame, busy: boolean): void;
  readonly held: boolean;
  /** While a controller on that side holds the handle: the turn whose -z runs along it. */
  holding(side: 0 | 1): Quaternion | undefined;
}

export interface WhipHost {
  audio: AudioContext;
  /** Table top centre, +z towards the person. */
  surface: Object3D;
  secrets: readonly string[];
  mate: Pick<Mate, "turnBack" | "swat" | "cushions" | "root">;
  message(key: "secret" | "owned", found: number, all: number): void;
  hit(): void;
}

export function createWhip({ audio, surface, secrets, mate, message, hit }: WhipHost): Whip {
  const group = new Group();
  const unlock = createUnlock(secrets);
  const bundle = createBundle();
  const world = createWorld();
  const hold = createHold(bundle, world);
  const skin = createSkin(bundle.tails);
  const handle = createHandle();
  const strikes = createStrikes({ mate, sound: createSound(audio), hit });
  const gestures = [createGesture(), createGesture()];
  const place = new Vector3();
  const middle = new Vector3();
  let shadow: Mesh | undefined;
  let held = false;
  let hands: Frame["hands"] | undefined;
  const turn = new Quaternion();
  let falls = false;
  let drawn = false;
  group.add(skin.mesh, handle.mesh);
  group.visible = false;

  /** The table, the cushions, and the body in front of them. */
  function surroundings(): void {
    surface.updateWorldMatrix(true, false);
    const e = surface.matrixWorld.elements;
    place.setFromMatrixPosition(surface.matrixWorld);
    world.table(place.x, place.y, place.z, Math.atan2(-e[2]!, e[0]!));
    world.soft = mate.cushions.length;
    mate.cushions.forEach(({ center, radius }, i) => {
      world.place(i, center.x, center.y, center.z, radius);
    });
    // The star's own body and head, over where it stands.
    mate.root.getWorldPosition(middle);
    world.place(2, middle.x, middle.y + 0.19, middle.z, 0.1);
    world.place(3, middle.x, middle.y + 0.33, middle.z, 0.062);
    const { top } = world;
    ON_TABLE.forEach(([x, z, y, radius], i) => {
      world.place(
        4 + i,
        top.x + x * top.cos + z * top.sin,
        top.y + y,
        top.z - x * top.sin + z * top.cos,
        radius,
      );
    });
  }

  function gain(what: "secret" | "owned"): void {
    message(what, unlock.found, new Set(secrets).size);
    if (what === "owned") falls = true;
  }

  return {
    group,
    get held() {
      return held;
    },
    found(id) {
      const what = unlock.find(id);
      if (what) gain(what);
    },
    holding(side) {
      const hand = hands?.[side];
      return hand && hold.hand === hand && hand.kind === "controller"
        ? turn.setFromRotationMatrix(hand.grip)
        : undefined;
    },
    update(frame, busy) {
      hands = frame.hands;
      if (!unlock.owned && !busy) {
        for (let i = 0; i < 2; i++) {
          const hand = frame.hands[i]!;
          if (
            gestures[i]!.update(
              frame.time,
              frame.head.position,
              hand.active ? place.setFromMatrixPosition(hand.grip) : undefined,
            ) &&
            unlock.earn()
          )
            gain("owned");
        }
      }
      if (!unlock.owned) return;
      group.visible = true;
      surroundings();
      if (hold.update(frame, busy)) {
        drawn = false;
        if (shadow) placeShadow(shadow, world);
      }
      if (falls) {
        falls = false;
        hold.drop();
      }
      const taken = hold.where === "held";
      if (taken !== held) {
        held = taken;
        mate.turnBack(taken);
      }
      const resting = hold.where === "rest";
      if (!shadow) {
        shadow = createShadow(bundle, world);
        group.add(shadow);
      }
      shadow.visible = resting || hold.where === "settle";
      handle.place(hold.pose);
      if (resting) {
        // Lying still it costs nothing: drawn once, then left alone.
        if (!drawn) draw();
        drawn = true;
        strikes.calm(frame);
        return;
      }
      drawn = false;
      bundle.advance(frame.dt, hold.pose, world);
      hold.after(frame.dt);
      draw();
      strikes.update(frame, bundle.echo.at, bundle.echo.contacts, bundle.echo.found, hold.hand);
    },
  };

  function draw(): void {
    skin.write(bundle.echo.at, bundle.echo.touch, bundle.strands, hold.pose);
  }
}
