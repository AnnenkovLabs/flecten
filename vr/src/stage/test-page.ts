import * as THREE from "three";
import type { Frame, Hand } from "../contracts";
import type { Case } from "./case-kit";
import { CASES } from "./cases";
import { createStage, type Result, stageStats, type TableStage } from "./host";
import { MATERIALS, SCENES } from "./scenes";

export interface Context {
  stage: TableStage;
  anchor: THREE.Group;
  /** Everything onError received. */
  errors: string[];
  /** Everything said, with when. */
  said: { text: string; at: number }[];
  hands: readonly [Hand, Hand];
  changes(): number;
  run(code: string, signal?: AbortSignal): Promise<Result>;
}
type CaseResult = { id: string; name: string; pass: boolean; detail: string };

declare global {
  interface Window {
    runScene(code: string): Promise<Result>;
    stage: TableStage;
    stageStats: typeof stageStats;
    stageResults?: CaseResult[];
    sceneResult?: Result & { ms: number; startMs: number };
  }
}

const query = new URLSearchParams(location.search);
const renderer = new THREE.WebGLRenderer({ antialias: true });
renderer.setSize(innerWidth, innerHeight);
renderer.shadowMap.enabled = true;
renderer.shadowMap.type = THREE.PCFShadowMap;
renderer.shadowMap.autoUpdate = false;
renderer.toneMapping = THREE.ACESFilmicToneMapping;
document.body.prepend(renderer.domElement);

const scene = new THREE.Scene();
scene.background = new THREE.Color("#2a1d18");
const camera = new THREE.PerspectiveCamera(50, innerWidth / innerHeight, 0.05, 20);
camera.position.set(0, 1.2, 0.02);
camera.lookAt(0, 0.95, -0.84);
scene.add(new THREE.HemisphereLight("#ffe9cf", "#3b3450", 1.5));
const lamp = new THREE.DirectionalLight("#ffd9a8", 2);
lamp.position.set(0.5, 2.2, 0.2);
lamp.target.position.set(0, 0.72, -0.8);
lamp.castShadow = true;
lamp.shadow.mapSize.set(1024, 1024);
Object.assign(lamp.shadow.camera, {
  left: -0.9,
  right: 0.9,
  top: 0.9,
  bottom: -0.9,
  near: 0.5,
  far: 3,
});
scene.add(lamp, lamp.target);

const lambert = (color: string) => new THREE.MeshLambertMaterial({ color });
const table = new THREE.Mesh(new THREE.BoxGeometry(1.5, 0.055, 0.85), lambert("#5a3a26"));
table.position.set(0, 0.6925, -0.74);
table.receiveShadow = true;
// A dusk window and a dim wall: the warm, low light the surfaces are made for.
const window_ = new THREE.Mesh(
  new THREE.PlaneGeometry(1.1, 1.0),
  new THREE.MeshBasicMaterial({ color: "#2f3550", toneMapped: false }),
);
window_.position.set(0.5, 1.25, -2.1);
const wall = new THREE.Mesh(
  new THREE.PlaneGeometry(8, 5),
  new THREE.MeshBasicMaterial({ color: "#2a1d18", toneMapped: false }),
);
wall.position.set(0, 1.2, -2.12);
// Where the teammate sits.
const mate = new THREE.Mesh(new THREE.SphereGeometry(0.17, 32, 24), lambert("#8f7bbd"));
mate.position.set(-0.88, 0.9, -0.95);
scene.add(table, wall, window_, mate);

const anchor = new THREE.Group();
anchor.position.set(0, 0.72, -0.74);
scene.add(anchor);

const hand = (): Hand => ({
  active: false,
  kind: "controller",
  grip: new THREE.Matrix4(),
  ray: new THREE.Matrix4(),
  tip: new THREE.Vector3(),
  previousTip: new THREE.Vector3(),
  squeeze: 0,
  grab: 0,
  primary: false,
  secondary: false,
  stick: { x: 0, y: 0 },
  stickDown: false,
  haptic() {},
});
const frame: Frame = {
  time: 0,
  dt: 1 / 72,
  head: { position: camera.position, quaternion: camera.quaternion },
  hands: [hand(), hand()],
  away: 0,
};

const caption = document.querySelector("#caption")!;
const said: Context["said"] = [];
let changes = 0;
const errors: string[] = [];
/** When the first sentence or object of the current run appeared. */
let firstAt = 0;
const stage = createStage(
  {
    anchor,
    say(text, signal) {
      said.push({ text, at: performance.now() });
      firstAt ||= performance.now();
      caption.textContent = text;
      // No voice here: the stage's own reading time paces the play.
      return signal.aborted ? Promise.resolve() : new Promise((done) => setTimeout(done, 50));
    },
    shadowDirty() {
      changes++;
      renderer.shadowMap.needsUpdate = true;
    },
    lookAt() {},
  },
  { onError: (error) => errors.push(error) },
);

const context: Context = {
  stage,
  anchor,
  errors,
  said,
  hands: frame.hands,
  changes: () => changes,
  run: (code, signal) => stage.play(code, MATERIALS, signal),
};
window.runScene = (code) => context.run(code);
window.stage = stage;
window.stageStats = stageStats;

const clock = new THREE.Timer();
renderer.setAnimationLoop(() => {
  clock.update();
  frame.dt = clock.getDelta();
  frame.time = clock.getElapsed();
  stage.update(frame);
  renderer.render(scene, camera);
});

const list = document.querySelector("#cases")!;
const rows = new Map<string, HTMLElement>();
let chain: Promise<unknown> = Promise.resolve();
const execute = (test: Case) =>
  (chain = chain.then(async (): Promise<CaseResult> => {
    const out = rows.get(test.id)!;
    out.textContent = "running";
    let pass = true;
    let detail: string;
    try {
      detail = await test.run(context);
    } catch (error) {
      pass = false;
      detail = error instanceof Error ? error.message : String(error);
    }
    out.textContent = pass ? "pass" : "fail";
    out.className = pass ? "pass" : "fail";
    out.title = detail;
    return { id: test.id, name: test.name, pass, detail };
  }) as Promise<CaseResult>);

const button = (label: string, action: () => void) => {
  const row = document.createElement("li");
  const press = document.createElement("button");
  press.textContent = label;
  press.onclick = action;
  row.append(press);
  list.append(row);
  return row;
};
const play = async (name: string) => {
  const began = performance.now();
  firstAt = 0;
  const result = await context.run(SCENES[name]!);
  window.sceneResult = { ...result, ms: performance.now() - began, startMs: firstAt - began };
};
for (const name of Object.keys(SCENES)) button(name, () => void play(name));
for (const test of CASES) {
  const out = document.createElement("span");
  button(test.name, () => void execute(test)).append(out);
  rows.set(test.id, out);
}

if (query.has("clean")) document.body.classList.add("clean");
const scenario = query.get("scene");
if (scenario) void play(scenario);
const wanted = query.get("case")?.split(",");
if (wanted) {
  const results = [];
  for (const test of CASES)
    if (wanted.includes("all") || wanted.includes(test.id))
      results.push((await execute(test)) as CaseResult);
  window.stageResults = results;
}
