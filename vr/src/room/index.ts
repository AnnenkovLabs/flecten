import { Color, Group, Mesh, Scene, Vector3 } from "three";
import type { Frame, Room } from "../contracts";
import { createCat } from "../mascot/cat";
import { CHARACTERS, type MascotShape } from "../mascot/characters";
import { createMate } from "../mascot/mate";
import type { PlushLight } from "../mascot/material";
import { createSubagents } from "../mascot/subagents";
import { ambience } from "../sound/ambience";
import { createBaubles } from "./baubles";
import {
  createBlobs,
  createClockHands,
  createFrost,
  createSashes,
  createScreen,
  createSteam,
  stoolBlobs,
} from "./effects";
import { createFire } from "./fire";
import { createFireShadows } from "./fire-shadows";
import { createFoliage } from "./foliage";
import { createGlobe } from "./globe";
import { createGlow } from "./glow";
import { CAT, FIRE, GLOBE, LAMP, LAPTOP, TABLE } from "./layout";
import { createLights } from "./lights";
import { loadBake } from "./loader";
import { createRoomMaterials } from "./material";
import { createMoonbeam } from "./moonbeam";
import { createOutside } from "./outside";
import { createSecrets, SECRETS } from "./secrets";
import { buildStatics } from "./statics";
import { createTwinkle } from "./twinkle";

/** The ambience's own volume, restored when the person is back inside. */
const VOLUME = 0.55;
const STILL = { x: 0, z: 0 };

export interface EveningRoom extends Room {
  /** The leaf of the door to the library; the places module hangs it on its hinges. */
  door: Mesh;
  /** Everything of the room but the teammate. */
  inside: Group;
  /** The person is in the hall or the library: the room and the teammate are not there. */
  away(on: boolean): void;
}

/** The evening room with its teammate. The host renders `scene` and calls `update` once a frame. */
export function createRoom(options: { mascot?: string } = {}): EveningRoom {
  const scene = new Scene();
  scene.background = new Color(0x1b1a20);
  const table = new Group();
  const side = new Group();
  const mantel = new Group();
  // Everything of the room but the teammate: a round hides it and shows the night instead.
  const inside = new Group();
  const groups = { room: inside, table, side };

  const { statics } = buildStatics();
  const materials = createRoomMaterials();
  let door = new Mesh();
  for (const part of statics) {
    if (part.ghost) continue;
    const mesh = new Mesh(part.geometry, part.lit ? materials.lit[part.surface] : materials.vertex);
    mesh.matrixAutoUpdate = false;
    // The door's leaf is the one thing of the statics that turns.
    if (part.loose) {
      door = mesh;
      inside.add(mesh);
    } else groups[part.group as keyof typeof groups].add(mesh);
  }

  const shape: MascotShape =
    options.mascot && options.mascot in CHARACTERS ? (options.mascot as MascotShape) : "star";
  const plushLight: PlushLight = {
    warm: { value: 1 },
    fire: { value: 1 },
    screen: { value: new Vector3(LAPTOP.x, TABLE.y + 0.1, LAPTOP.z) },
    lampAt: { value: new Vector3(LAMP.x, LAMP.y, LAMP.z) },
    fireAt: { value: new Vector3(FIRE.x, FIRE.y, FIRE.z) },
  };
  const mate = createMate(shape, plushLight, () => ambience.key());
  const subagents = createSubagents({ table, mantel }, plushLight, shape);

  const time = { value: 0 };
  const lights = createLights();
  const glow = createGlow(time);
  const fire = createFire();
  const shadows = createFireShadows();
  const outside = createOutside();
  const sashes = createSashes();
  const frost = createFrost();
  const screen = createScreen();
  const clock = createClockHands();
  const foliage = createFoliage();
  const baubles = createBaubles();
  const globe = createGlobe();
  const cat = createCat(plushLight);
  const secrets = createSecrets(globe.touchable, cat.touchable);
  const stageAnchor = new Group();
  stageAnchor.position.set(TABLE.x, TABLE.y, TABLE.z);
  table.add(
    stageAnchor,
    globe.group,
    createBlobs([[GLOBE.x, TABLE.y + 0.0016, GLOBE.z, 0.095, 0.095, 0.6]]),
    lights.tableShadow,
    screen.mesh,
    createSteam(time),
  );
  side.add(createBlobs(stoolBlobs()), shadows.side);
  inside.add(shadows.room, createMoonbeam(time));
  table.add(mate.tableShadow);
  // The cat on its pouf.
  inside.add(createBlobs([[CAT.x, CAT.seat - 0.008, CAT.z, 0.2, 0.18, 0.5]]));
  inside.add(
    table,
    side,
    mantel,
    lights.group,
    glow.group,
    fire.group,
    outside.group,
    sashes,
    frost,
    clock.mesh,
  );
  inside.add(foliage.mesh, baubles.mesh, createTwinkle(time), cat.group, secrets.group);
  scene.add(inside, mate.root);

  let working = false;
  let breathing = 0;
  let now = 0;
  let gone = false;

  return {
    scene,
    stageAnchor,
    table,
    mate,
    touchables: secrets.touchables,
    secrets: SECRETS,
    onSecret: secrets.on,
    door,
    inside,
    away(on) {
      gone = on;
      inside.visible = mate.root.visible = !on;
      // The fire still crackles behind the doors.
      ambience.volume(on ? VOLUME * 0.4 : VOLUME);
    },
    ready: Promise.all([loadBake(statics, materials.light), outside.ready]).then(() => {}),
    setState(state) {
      working = state.working;
      subagents.set(state.subagents);
    },
    ember() {
      fire.ember(now);
      ambience.crack();
    },
    celebrate() {
      outside.celebrate();
      fire.flare();
      ambience.crack(0.4);
    },
    shadowDirty: () => lights.invalidate(),
    update(frame: Frame) {
      const { dt } = frame;
      now = time.value = frame.time;
      if (gone) return ambience.update(frame.head, 0, 0);
      const night = frame.away > 0.5;
      if (night === inside.visible) {
        inside.visible = !night;
        ambience.volume(night ? 0 : VOLUME);
      }
      if (night) {
        // Only the teammate is out there, lit a little warmer than the snow around it.
        plushLight.warm.value = 0.85;
        plushLight.fire.value = 0.7;
        mate.update(frame, STILL);
        ambience.update(frame.head, 0, 0);
        return;
      }
      const busy = working || mate.mood === "working";
      fire.update(now, dt, busy ? 1 : 0);
      shadows.update(now, fire.level);
      breathing += ((mate.mood === "thinking" ? 1 : 0) - breathing) * Math.min(1, dt * 1.5);
      const lamp = 1 + Math.sin(now * 1.7) * 0.09 * breathing;
      materials.light.lamp.value = lamp;
      materials.light.fire.value = fire.level;
      plushLight.warm.value = lamp;
      plushLight.fire.value = fire.level;
      glow.set(lamp, fire.level);
      lights.set(lamp, fire.level);

      mate.update(frame, STILL);
      side.position.set(mate.offset.x, 0, mate.offset.z);
      subagents.update(now, dt);
      outside.update(now, dt);
      foliage.set(now, fire.level, lamp);
      baubles.set(fire.level, lamp);
      clock.update();
      globe.update(now, dt);
      cat.update(now, dt);
      secrets.update(dt);
      screen.scroll(dt, busy);
      ambience.update(frame.head, fire.level, outside.wind);
    },
  };
}
