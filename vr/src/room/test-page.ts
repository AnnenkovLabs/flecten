/**
 * room-test.html: the room alone, seated, with every mood and gesture on keys and in the query.
 * The hidden game: `r` turns its back, `x` lands a blow on a cushion.
 */
import { PerspectiveCamera, Vector3, WebGLRenderer } from "three";
import type { Frame, Hand, Mate, Mood } from "../contracts";
import { ambience } from "../sound/ambience";
import { createRoom } from "./index";
import { applyLook } from "./look";

const query = new URLSearchParams(location.search);
const renderer = new WebGLRenderer({ antialias: true, powerPreference: "high-performance" });
renderer.setPixelRatio(Math.min(devicePixelRatio, 2));
renderer.setSize(innerWidth, innerHeight);
applyLook(renderer);
document.body.prepend(renderer.domElement);

const room = createRoom({ mascot: query.get("mascot") ?? "star" });
const camera = new PerspectiveCamera(62, innerWidth / innerHeight, 0.05, 40);
/** [eye, target, field of view] */
const VIEWS: Record<string, [number, number, number, number, number, number, number]> = {
  seated: [0, 1.15, 0.335, 0, 1.08, -0.9, 62],
  wide: [0.9, 1.75, 1.1, 0.05, 0.9, -1.8, 78],
  close: [0.1, 1.14, -0.5, 0, 1.03, -1.36, 40],
  window: [0.15, 1.25, -0.9, 0.95, 1.4, -3.3, 56],
  fire: [-0.75, 1.15, -1.5, -1.25, 0.55, -3.1, 50],
  tree: [0.3, 1.3, -0.7, 2.0, 0.85, -2.55, 50],
  whip: [0, 1.15, 0.335, 0, 0.93, -0.84, 30],
  side: [0.85, 1.0, -0.72, 0, 0.87, -0.84, 34],
  swat: [0.35, 1.1, 0.02, 0, 0.9, -0.82, 32],
  stocking: [-0.7, 1.15, -1.5, -1.22, 0.95, -2.8, 24],
  bauble: [0.9, 1.15, -1.0, 1.8, 1.02, -2.3, 24],
  clock: [-0.5, 1.3, -1.4, -1.25, 1.62, -2.95, 28],
  cat: [-1.35, 0.95, -1.7, -2.02, 0.42, -2.6, 36],
  globe: [-0.4, 1.02, -0.56, -0.66, 0.8, -0.93, 36],
  shelf: [-0.4, 1.2, -0.6, -2.3, 0.75, -1.5, 55],
  table: [0, 1.5, 0.1, 0, 0.7, -0.8, 55],
  low: [0.05, 0.86, -0.05, -0.12, 0.7, -0.9, 66],
  right: [0, 1.15, 0.3, 2, 0.9, -1.2, 72],
  left: [0, 1.15, 0.3, -2, 0.9, -1.2, 72],
};
const view = VIEWS[query.get("view") ?? "seated"] ?? VIEWS.seated!;
camera.position.set(view[0], view[1], view[2]);
camera.lookAt(view[3], view[4], view[5]);
camera.fov = view[6];
camera.updateProjectionMatrix();
const look = { x: 0, y: 0 };
const base = camera.quaternion.clone();
const turn = camera.quaternion.clone();
const up = new Vector3(0, 1, 0);
const across = new Vector3(1, 0, 0);
window.addEventListener("pointermove", (event) => {
  look.x = (event.clientX / innerWidth) * 2 - 1;
  look.y = (event.clientY / innerHeight) * 2 - 1;
});

const hand = (): Hand => ({
  active: false,
  kind: "controller",
  grip: camera.matrix.clone(),
  ray: camera.matrix.clone(),
  tip: new Vector3(),
  previousTip: new Vector3(),
  squeeze: 0,
  grab: 0,
  primary: false,
  secondary: false,
  stick: { x: 0, y: 0 },
  stickDown: false,
  haptic: () => {},
});
/** `?t=` starts the clock later, to catch what only happens now and then. */
const start = Number(query.get("t") ?? 0);
const frame: Frame = {
  time: start,
  dt: 0,
  head: { position: camera.position, quaternion: camera.quaternion },
  hands: [hand(), hand()],
  away: Number(query.get("away") ?? 0),
};

const MOODS: Mood[] = ["idle", "listening", "thinking", "working", "waiting", "showing", "resting"];
const GESTURES: Record<string, Parameters<Mate["play"]>[0]> = {
  w: "wave",
  n: "nod",
  h: "hop",
  i: "wince",
  s: "shrug",
  p: "present",
};
let talking = query.has("talk");
let hearing = query.has("hear");
let working = false;
let helpers = Number(query.get("subagents") ?? 0);
let backed = query.has("back");
room.mate.turnBack(backed);
/** A blow from the person's side and above, on cushion 0 or 1, at `speed` metres per second. */
const swat = (side: number, speed: number): boolean => {
  const { center, radius } = room.mate.cushions[side]!;
  const from = camera.position.clone().sub(center).normalize();
  const at = center.clone().addScaledVector(from, radius);
  return room.mate.swat(
    at,
    from
      .multiplyScalar(-0.8)
      .add(new Vector3(side === 0 ? 0.3 : -0.3, -0.5, 0))
      .setLength(speed),
  );
};
room.onSecret((id) => console.log(`secret ${id}`));
const setState = (): void =>
  room.setState({
    working,
    subagents: Array.from({ length: helpers }, (_, i) => ({ id: String(i), name: `helper ${i}` })),
  });
const setMood = (mood: Mood): void => {
  room.mate.setMood(mood);
  working = mood === "working";
  setState();
};
setMood((query.get("mood") as Mood | null) ?? "idle");

window.addEventListener("keydown", (event) => {
  ambience.start(new AudioContext());
  if (event.repeat) return;
  const mood = MOODS[Number(event.key) - 1];
  if (mood) setMood(mood);
  const gesture = GESTURES[event.key];
  if (gesture) room.mate.play(gesture);
  if (event.key === "e") room.ember();
  if (event.key === "c") room.celebrate();
  if (event.key === "b") helpers = (helpers + 1) % 7;
  if (event.key === "t") talking = !talking;
  if (event.key === "l") hearing = !hearing;
  if (event.key === "a") frame.away = frame.away ? 0 : 1;
  if (event.key === "r") {
    backed = !backed;
    room.mate.turnBack(backed);
  }
  if (event.key === "x") swat(Math.random() > 0.5 ? 1 : 0, 4);
  setState();
});

// Counts the shadow pass apart, so both eyes can be reckoned as twice the rest.
let shadowCalls = 0;
let shadowTriangles = 0;
const shadows = renderer.shadowMap.render.bind(renderer.shadowMap);
renderer.shadowMap.render = (...args: Parameters<typeof shadows>) => {
  const { calls, triangles } = renderer.info.render;
  shadows(...args);
  shadowCalls = renderer.info.render.calls - calls;
  shadowTriangles = renderer.info.render.triangles - triangles;
};

let previous = 0;
let frames = 0;
renderer.setAnimationLoop((now) => {
  frame.dt = Math.min((now - previous) / 1000 || 0.016, 0.05);
  previous = now;
  frame.time += frame.dt;
  camera.quaternion.copy(base);
  camera.quaternion.premultiply(turn.setFromAxisAngle(up, -look.x * 0.6));
  camera.quaternion.multiply(turn.setFromAxisAngle(across, -look.y * 0.35));
  room.mate.speaking(
    talking
      ? Math.max(0, Math.sin(frame.time * 9) * 0.35 + Math.sin(frame.time * 3.3) * 0.25 + 0.35)
      : 0,
  );
  room.mate.hearing(hearing ? 0.4 + Math.sin(frame.time * 7) * 0.3 : 0);
  room.update(frame);
  renderer.render(room.scene, camera);
  frames++;
});

window.addEventListener("resize", () => {
  camera.aspect = innerWidth / innerHeight;
  camera.updateProjectionMatrix();
  renderer.setSize(innerWidth, innerHeight);
});

const gesture = query.get("gesture") as Parameters<Mate["play"]>[0] | null;
Object.assign(window, {
  test: {
    room,
    renderer,
    camera,
    swat,
    /** Stops the clock and moves it on by hand, for film strips that do not depend on the machine. */
    step(seconds: number): void {
      renderer.setAnimationLoop(null);
      for (let left = Math.round(seconds * 72); left > 0; left--) {
        frame.dt = 1 / 72;
        frame.time += frame.dt;
        room.update(frame);
        renderer.render(room.scene, camera);
      }
    },
    ready: room.ready
      .then(() => renderer.compileAsync(room.scene, camera))
      .then(() => {
        if (gesture) room.mate.play(gesture);
        if (query.has("ember")) room.ember();
        if (query.has("celebrate")) room.celebrate();
        // `?stir` shakes the snow globe, `?pet` strokes the cat.
        if (query.has("stir")) room.touchables[0]?.press?.(hand(), new Vector3());
        if (query.has("pet")) room.touchables[1]?.hold?.(hand(), 0);
        // `?secret=2` pokes that touchable.
        if (query.has("secret"))
          room.touchables[Number(query.get("secret"))]?.press?.(hand(), new Vector3());
      }),
    info: () => ({
      frames,
      eye: {
        calls: renderer.info.render.calls - shadowCalls,
        triangles: renderer.info.render.triangles - shadowTriangles,
      },
      shadow: { calls: shadowCalls, triangles: shadowTriangles },
    }),
  },
});
