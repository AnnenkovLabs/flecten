import {
  BoxGeometry,
  Color,
  CylinderGeometry,
  Group,
  Mesh,
  MeshBasicMaterial,
  PerspectiveCamera,
  Quaternion,
  Scene,
  SphereGeometry,
  Vector2,
  Vector3,
  WebGLRenderer,
} from "three";
import { RoundedBoxGeometry } from "three/examples/jsm/geometries/RoundedBoxGeometry.js";
import type { Frame, VoiceEvent } from "../contracts";
import { createDesk } from "../desk/desk";
import { contactShadow, fuzz, matte } from "../desk/materials";
import { setAudio } from "../desk/sound";
import { createHand } from "../hands/hands";
import { createTouch } from "../hands/touch";
import { languageOf, setLanguage } from "../text";
import { createVoice } from "../voice/voice";
import { createAgent } from "./agent";
import { fakeTransport } from "./fake";

/** The whole desk against the scripted daemon, with the mouse as the right hand. */
const query = new URLSearchParams(location.search);
const lang = query.get("lang");
if (lang) setLanguage(languageOf(lang));

const renderer = new WebGLRenderer({ antialias: true });
renderer.setPixelRatio(Math.min(devicePixelRatio, 2));
renderer.setSize(innerWidth, innerHeight);
document.body.append(renderer.domElement);

const scene = new Scene();
scene.background = new Color(0x241f27);
const camera = new PerspectiveCamera(58, innerWidth / innerHeight, 0.05, 20);
camera.position.set(0, 1.27, 0.08);
camera.lookAt(0, 0.73, -0.7);

const surface = new Group();
surface.position.set(0, 0.72, -0.74);
const top = new Mesh(new RoundedBoxGeometry(1.5, 0.055, 0.85, 4, 0.02), matte(0x8f5d36));
top.position.y = -0.0275;
surface.add(top);
for (const x of [-0.66, 0.66])
  for (const z of [-0.34, 0.34]) {
    const leg = new Mesh(new CylinderGeometry(0.03, 0.024, 0.67, 20), matte(0x6d4428));
    leg.position.set(x, -0.39, z);
    surface.add(leg);
  }
const floor = new Mesh(new BoxGeometry(8, 0.02, 8), new MeshBasicMaterial({ color: 0x2c2428 }));
floor.position.y = -0.01;
const mate = new Group();
const body = new Mesh(new SphereGeometry(0.15, 40, 28), fuzz(0xb7a1e8));
for (const x of [-0.05, 0.05]) {
  const eye = new Mesh(new SphereGeometry(0.014, 16, 12), matte(0x1b1a20, 0.7));
  eye.position.set(x, 0.03, 0.142);
  mate.add(eye);
}
mate.add(body);
mate.position.set(0, 0.15, -0.34);
surface.add(mate, contactShadow(0.26, 0.26));
surface.children.at(-1)!.position.set(0, 0.001, -0.34);
scene.add(surface, floor);

const touch = createTouch();
const transport = fakeTransport(undefined, Number(query.get("speed") ?? 1));
const agent = createAgent(transport, undefined);
/** Stands in for the games: a round lasts until `test.round(false)`. */
const played: string[] = [];
let finish: (() => void) | undefined;
const desk = createDesk({
  surface,
  scene,
  agent,
  touch,
  play(kind) {
    played.push(kind);
    desk.setPlaying(true);
    return new Promise((resolve) => {
      finish = () =>
        resolve({ kind, completed: true, score: 0, accuracy: 0, seconds: 0, calories: 0 });
    });
  },
  stopped: () => round(false),
});
function round(on: boolean): void {
  desk.setPlaying(on);
  if (!on) finish?.();
}
const voice = createVoice(agent, { mouth: mate, head: camera, caption: desk.caption });
const ears = new Set<(event: VoiceEvent) => void>();
desk.listenTo({
  say: (text) => voice.say(text),
  hush: () => voice.hush(),
  on(listener) {
    ears.add(listener);
    return () => ears.delete(listener);
  },
});

const hands = [createHand(), createHand()] as const;
const mouse = hands[1];
mouse.tip.set(0, 9, 0);
mouse.previousTip.copy(mouse.tip);
const pointer = new Vector2();
const direction = new Vector3();
const forward = new Vector3(0, 0, -1);
const turned = new Quaternion();
const one = new Vector3(1, 1, 1);
window.addEventListener("pointermove", (event: PointerEvent) => {
  pointer.set((event.clientX / innerWidth) * 2 - 1, 1 - (event.clientY / innerHeight) * 2);
  touch.raycaster.setFromCamera(pointer, camera);
  direction.copy(touch.raycaster.ray.direction);
  mouse.ray.compose(camera.position, turned.setFromUnitVectors(forward, direction), one);
  mouse.active = true;
});
addEventListener("pointerdown", () => {
  if (mouse.squeeze === 0) setAudio(new AudioContext());
  mouse.squeeze = 1;
});
addEventListener("pointerup", () => (mouse.squeeze = 0));

const frame: Frame = {
  time: 0,
  dt: 0,
  head: { position: camera.position, quaternion: camera.quaternion },
  hands,
  away: 0,
};
let previous = performance.now();
renderer.setAnimationLoop((now) => {
  frame.dt = Math.min(0.05, Math.max(0, (now - previous) / 1000));
  previous = now;
  frame.time += frame.dt;
  touch.update(frame);
  desk.update(frame);
  voice.update();
  renderer.render(scene, camera);
});

void agent.start();

Object.assign(window, {
  test: {
    hear(text: string) {
      for (const ear of ears) ear({ type: "speech.started" });
      for (const ear of ears) ear({ type: "speech.ended" });
      for (const ear of ears) ear({ type: "heard", text });
    },
    sent: transport.sent,
    played,
    round,
    stats: () => renderer.info.render,
    look: (height: number) => camera.lookAt(0, height, -0.7),
    /** Where a point of the room is on the screen, to click it. */
    project(point: [number, number, number]) {
      const at = new Vector3(...point).project(camera);
      return [((at.x + 1) / 2) * innerWidth, ((1 - at.y) / 2) * innerHeight];
    },
    /** A camera anywhere, for example level with a board to tell a real tilt from perspective. */
    view(from: [number, number, number], to: [number, number, number], fov = 58) {
      camera.position.set(...from);
      camera.lookAt(...to);
      camera.fov = fov;
      camera.updateProjectionMatrix();
    },
    agent,
  },
});
