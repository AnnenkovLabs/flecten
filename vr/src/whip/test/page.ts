// whip-test.html: ?compare shows 30 fully solved tails (left) against 90 echo tails (right) on one swing.
import {
  AmbientLight,
  BoxGeometry,
  Color,
  Group,
  Mesh,
  MeshStandardMaterial,
  type Object3D,
  PerspectiveCamera,
  Scene,
  Vector3,
  WebGLRenderer,
} from "three";
import type { Frame, Mate } from "../../contracts";
import { applyLook } from "../../room/look";
import { createPose } from "../sim";
import { createEchoed, createPlain, type Model } from "./compare";
import { createHandScript, STILL, swingKeys } from "./hand";
import { measure } from "./measure";
import { poseFromGrip } from "./pose";
import { createRun, teammate } from "./run";
import { createTarget } from "./target";
import { toWav } from "./wav";

const query = new URLSearchParams(location.search);
const renderer = new WebGLRenderer({ antialias: true });
renderer.setSize(innerWidth, innerHeight);
applyLook(renderer);
document.body.prepend(renderer.domElement);
const camera = new PerspectiveCamera(70, innerWidth / innerHeight, 0.03, 30);

/** The real room behind, when it loads; a plain table otherwise. */
async function backdrop(): Promise<{
  scene: Scene;
  surface: Object3D;
  mate?: Mate;
  update(frame: Partial<Frame> & { time: number; dt: number }): void;
}> {
  const head = { position: camera.position, quaternion: camera.quaternion };
  try {
    const module = (await import(
      /* @vite-ignore */ `${"/src/room/index.ts"}`
    )) as typeof import("../../room/index");
    const room = module.createRoom();
    await room.ready;
    const update = (frame: Partial<Frame> & { time: number; dt: number }): void => {
      room.update({ away: 0, head, hands: [] as never, ...frame });
      (room as { flushShadows?(renderer: WebGLRenderer): void }).flushShadows?.(renderer);
    };
    update({ time: 0, dt: 1 });
    return { scene: room.scene as Scene, surface: room.stageAnchor, mate: room.mate, update };
  } catch (error) {
    console.warn("Room backdrop unavailable", error);
    const scene = new Scene();
    scene.background = new Color(0x232131);
    const top = new Mesh(
      new BoxGeometry(1.5, 0.055, 0.85),
      new MeshStandardMaterial({ color: 0x8a5a38, roughness: 0.6 }),
    );
    top.position.set(0, 0.6925, -0.74);
    const surface = new Group();
    surface.position.set(0, 0.72, -0.74);
    scene.add(top, surface, new AmbientLight(0xffe0c0, 1.6));
    return { scene, surface, update: () => {} };
  }
}

const room = await backdrop();
localStorage.setItem("flecten.whip", JSON.stringify({ found: [], projects: ["test"] }));
const audio = new AudioContext();
const target = createTarget();
/** The room's own teammate when it has its cushions; the stand-in otherwise, and always for sound and timing. */
const real = query.has("standin") ? undefined : room.mate;
if (!real) room.scene.add(target.group);
if (!real && room.mate) room.mate.root.visible = false;

const VIEWS: Record<string, readonly [number, number, number, number, number, number, number]> = {
  seat: [0.02, 1.27, 0.08, 0.06, 0.86, -0.75, 70],
  table: [0.36, 1.2, -0.17, 0.57, 0.72, -0.62, 44],
  close: [0.33, 1.23, -0.36, 0.12, 1.19, -0.57, 52],
  side: [0.82, 1.3, -0.3, -0.02, 0.9, -0.74, 50],
};
function view(name: string): void {
  const [x, y, z, ax, ay, az, fov] = VIEWS[name]!;
  camera.position.set(x, y, z);
  camera.lookAt(ax, ay, az);
  camera.fov = fov;
  camera.updateProjectionMatrix();
}
view("seat");

const hits = { sentences: 0 };
const host = { surface: room.surface, hit: () => hits.sentences++ };
let frameOfMain: Frame | undefined;
const main = createRun(
  host,
  audio,
  real ? teammate(real, () => room.update(frameOfMain!)) : target,
);
frameOfMain = main.script.frame;
room.scene.add(main.whip.group);
main.step();

let compare:
  | { left: ReturnType<typeof createPlain>; right: ReturnType<typeof createEchoed> }
  | undefined;
const script = createHandScript();
let compareKeys = [STILL, STILL];
let compareSince = 0;
const pose = createPose();

/** The stand-in's cushions and body as the product sees them. */
function surround(model: Model): void {
  target.cushions.forEach((c, i) => {
    model.world.place(i, c.center.x, c.center.y, c.center.z, c.radius);
  });
  model.world.place(2, 0, 0.93, -0.92, 0.1);
  model.world.place(3, 0, 1.045, -0.91, 0.062);
  model.world.soft = 2;
  model.world.table(0, 0.72, -0.74, 0);
}

function compareStep(dt: number): void {
  script.frame.time += dt;
  script.follow(compareKeys, script.frame.time - compareSince);
  poseFromGrip(script.right.grip, pose);
  target.update(dt);
  for (const model of [compare!.left, compare!.right]) {
    surround(model);
    model.step(dt, pose);
  }
}

function draw(): void {
  if (!compare) {
    renderer.render(room.scene, camera);
    return;
  }
  const half = innerWidth / 2;
  camera.aspect = half / innerHeight;
  camera.updateProjectionMatrix();
  renderer.setScissorTest(true);
  [compare.left, compare.right].forEach((model, i) => {
    compare!.left.mesh.visible = compare!.right.mesh.visible = false;
    model.mesh.visible = true;
    renderer.setViewport(i * half, 0, half, innerHeight);
    renderer.setScissor(i * half, 0, half, innerHeight);
    renderer.render(room.scene, camera);
  });
}

Object.assign(window, {
  test: {
    view,
    hits,
    target,
    run: main,
    advance(seconds: number): void {
      for (let t = 0; t < seconds - 1e-6; t += 1 / 72) compare ? compareStep(1 / 72) : main.step();
    },
    shot(): string {
      // Headless captures drop a mesh now and then; a few passes settle it.
      for (let i = 0; i < 3; i++) {
        draw();
        renderer.getContext().finish();
      }
      draw();
      return renderer.domElement.toDataURL("image/png");
    },
    compare(): void {
      compare = { left: createPlain(30), right: createEchoed(90) };
      main.whip.group.visible = false;
      room.scene.add(compare.left.mesh, compare.right.mesh);
      script.follow(compareKeys, 0);
      poseFromGrip(script.right.grip, pose);
      compare.left.reset(pose);
      compare.right.reset(pose);
      compareSince = 0;
    },
    compareSwing(power: number): void {
      compareKeys = swingKeys(power);
      compareSince = script.frame.time;
    },
    measure: (mode: Parameters<typeof measure>[3]) => measure(audio, room.surface, surround, mode),
    /** The real whip against the audio clock, stepped frame by frame: one swing of the given power. */
    async sound(
      power: number,
    ): Promise<{ wav: string; swats: typeof target.log; pulses: Array<[number, number]> }> {
      const rate = 48000;
      // The whole take, lift and swing runs against the audio clock; the lead-in is cut off afterwards.
      const lead = 130,
        frames = 230;
      const context = new OfflineAudioContext(2, Math.ceil((rate * frames) / 72), rate);
      const head = new Vector3(0, 1.22, 0.02);
      context.listener.positionX.value = head.x;
      context.listener.positionY.value = head.y;
      context.listener.positionZ.value = head.z;
      const run = createRun(host, context);
      // The recorded slaps are loading.
      await new Promise((done) => setTimeout(done, 600));
      run.take();
      for (let k = 1; k < frames; k++) {
        void context.suspend(k / 72).then(() => {
          if (k === 100) run.swing(power);
          if (k === lead) {
            run.mate.log.length = 0;
            run.script.right.pulses.length = 0;
          }
          run.step();
          return context.resume();
        });
      }
      const whole = await context.startRendering();
      const from = Math.floor((rate * lead) / 72);
      const cut = new AudioBuffer({
        length: whole.length - from,
        numberOfChannels: 2,
        sampleRate: rate,
      });
      for (let c = 0; c < 2; c++) cut.copyToChannel(whole.getChannelData(c).subarray(from), c);
      return { wav: toWav(cut), swats: run.mate.log, pulses: run.script.right.pulses };
    },
  },
});

document.title = "ready";
if (query.has("compare")) (window as unknown as { test: { compare(): void } }).test.compare();
