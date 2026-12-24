// games-test.html: ?round=blades|toss|squats &player=arm|wrist|still &signal=passed@12,failed@20,freeze@22,resume@26,finished@32,stop@9,button@9
// &manual &view=side|down &eye=1.62 &yaw=40 &pitch=20 (where the camera looks) &area=1.4 (metres square)
// &gentle &reps=8 &lang=ru
import "@fontsource/nunito/600.css";
import "@fontsource/nunito/800.css";
import {
  AmbientLight,
  CircleGeometry,
  Color,
  Fog,
  Group,
  Mesh,
  MeshBasicMaterial,
  PerspectiveCamera,
  PlaneGeometry,
  Scene,
  Vector3,
  WebGLRenderer,
} from "three";
import type { RoundResult } from "../../contracts";
import { createTouch } from "../../hands";
import { applyLook } from "../../room/look";
import { languageOf, setLanguage } from "../../text";
import { createGames, type GamesOptions, type Target } from "../index";
import { createPlayer, type Style } from "./player";
import { renderSong } from "./wav";

const query = new URLSearchParams(location.search);
const kind = (query.get("round") ?? "blades") as RoundResult["kind"];
const style = (query.get("player") ?? "arm") as Style;
const manual = query.has("manual");
const UP = new Vector3(0, 1, 0);
const signals = (query.get("signal") ?? "")
  .split(",")
  .filter(Boolean)
  .map((s) => ({ name: s.split("@")[0]!, at: Number(s.split("@")[1]), done: false }));

const renderer = new WebGLRenderer({ antialias: true });
renderer.setSize(innerWidth, innerHeight);
applyLook(renderer);
document.body.prepend(renderer.domElement);
const camera = new PerspectiveCamera(
  Number(query.get("fov") ?? 82),
  innerWidth / innerHeight,
  0.05,
  150,
);

interface Backdrop {
  scene: Scene;
  mate?: NonNullable<GamesOptions["mate"]>;
  update(time: number, dt: number, away: number): void;
}

/** The room as a backdrop, whichever shape it has today; a plain evening floor if it does not load. */
async function backdrop(): Promise<Backdrop> {
  try {
    const module = (await import(/* @vite-ignore */ `${"/src/room/index.ts"}`)) as {
      createRoom(): Record<string, unknown>;
    };
    const room = module.createRoom() as unknown as {
      scene: Scene;
      ready: Promise<void>;
      mate?: NonNullable<Backdrop["mate"]>;
      update(...values: unknown[]): void;
      flushShadows?(renderer: WebGLRenderer): void;
    };
    await room.ready;
    // Stills are far apart: let the room finish whatever it eases.
    const frame = {
      time: 0,
      dt: manual ? 1 : 1 / 72,
      away: 0,
      head: { position: camera.position, quaternion: camera.quaternion },
      hands: [],
    };
    const update = (time: number, dt: number, away: number): void => {
      if (room.mate) room.update({ ...frame, time, dt, away });
      else room.update(time, away, 0);
      room.flushShadows?.(renderer);
    };
    update(0, 1, 0);
    return { scene: room.scene, ...(room.mate ? { mate: room.mate } : {}), update };
  } catch (error) {
    console.warn("Room backdrop unavailable", error);
    const scene = new Scene();
    scene.background = new Color(0x232131);
    scene.fog = new Fog(0x232131, 3, 9);
    const floor = new Mesh(
      new PlaneGeometry(9, 9).rotateX(-Math.PI / 2),
      new MeshBasicMaterial({ color: 0x4a362c }),
    );
    const wall = new Mesh(new PlaneGeometry(9, 4), new MeshBasicMaterial({ color: 0x4d3f47 }));
    wall.position.set(0, 2, -4.6);
    const window_ = new Mesh(
      new PlaneGeometry(1.5, 1.4),
      new MeshBasicMaterial({ color: 0x35507e }),
    );
    window_.position.set(0.8, 1.5, -4.55);
    const rug = new Mesh(
      new CircleGeometry(1.18, 48).rotateX(-Math.PI / 2),
      new MeshBasicMaterial({ color: 0x6d4a55 }),
    );
    rug.position.set(0, 0.015, -0.6);
    scene.add(floor, rug, wall, window_, new AmbientLight());
    return { scene, update: () => {} };
  }
}

setLanguage(languageOf(query.get("lang") ?? "en"));
const audio = new AudioContext();
// Stepped by hand there is no clock to follow: the round keeps its own time.
if (manual) await audio.suspend();
const room = await backdrop();
const touch = createTouch();
const games = createGames({
  audio,
  renderer,
  touch,
  ...(room.mate ? { mate: room.mate } : {}),
  gentle: () => query.has("gentle"),
  reps: () => Number(query.get("reps") ?? 6),
  playArea: query.has("area")
    ? () => {
        const half = Number(query.get("area")) / 2;
        return [
          { x: -half, z: -half },
          { x: half, z: -half },
          { x: half, z: half },
          { x: -half, z: half },
        ];
      }
    : () => undefined,
});
const holder = new Group();
holder.add(games.group);
room.scene.add(holder);
await document.fonts.load("800 40px Nunito", "Aa1Я");

const eye = Number(query.get("eye") ?? 1.62);
const player = createPlayer(style, eye);
const targets: Target[] = [];
const spread = { count: 0, x: 0, low: 9, high: -9 };
const seen = new Set<string>();
let time = 0;
let result: RoundResult | undefined;
const buzzes: number[] = [0, 0];
player.frame.hands.forEach((hand, i) => {
  hand.haptic = () => buzzes[i]!++;
});
const controller = new AbortController();
/** Stuck down from their moment on: the upper button. */
const held = new Set<string>();

/** Degrees to the right and up, on top of the usual glance at the lanes; also set from outside. */
const look = { yaw: Number(query.get("yaw") ?? 0), pitch: Number(query.get("pitch") ?? 0) };
const view = (): void => {
  const head = player.frame.head.position;
  if (query.get("view") === "side") {
    camera.position.set(1.9, 1.9, 0.7);
    camera.lookAt(0, 1, -0.9);
  } else if (query.get("view") === "down") {
    camera.position.copy(head);
    camera.lookAt(head.x, 0, head.z - 0.55);
  } else {
    camera.position.copy(head);
    camera.lookAt(head.x, head.y - 0.2, head.z - 1.4);
    camera.rotateOnWorldAxis(UP, (-look.yaw * Math.PI) / 180);
    camera.rotateX((look.pitch * Math.PI) / 180);
  }
};

function step(dt: number): void {
  time += dt;
  const count = games.targets(targets);
  for (let i = 0; i < count; i++) {
    const t = targets[i]!;
    // The first sight of each cube in its lane.
    const key = `${Math.round((time + t.due) * 10)}:${t.hand}`;
    if (t.kind === "cube" && !seen.has(key)) {
      seen.add(key);
      spread.count++;
      spread.x += Math.abs(t.position.x);
      spread.low = Math.min(spread.low, t.position.y);
      spread.high = Math.max(spread.high, t.position.y);
    }
  }
  player.raised = time > 0.6 && time < 2.8;
  player.update(time, dt, targets, count);
  for (const s of signals) {
    if (s.done || time < s.at) continue;
    s.done = true;
    if (s.name === "passed" || s.name === "failed")
      games.signal({ type: "tests", passed: s.name === "passed" });
    else if (s.name === "finished") games.signal({ type: "finished", ok: true });
    else if (s.name === "freeze" || s.name === "resume")
      games.signal({ type: "freeze", frozen: s.name === "freeze" });
    else if (s.name === "stop") controller.abort();
    else held.add(s.name);
  }
  player.frame.hands[1].secondary = held.has("button");
  view();
  touch.update(player.frame);
  games.update(player.frame, camera);
  player.frame.away = games.outside ? 1 : 0;
  room.update(time, dt, player.frame.away);
}

function render(): void {
  renderer.render(room.scene, camera);
}

/** Draw calls and triangles the rounds add to one eye. */
function stats(): { calls: number; triangles: number; roomCalls: number; roomTriangles: number } {
  holder.visible = false;
  renderer.render(room.scene, camera);
  const bare = { calls: renderer.info.render.calls, triangles: renderer.info.render.triangles };
  holder.visible = true;
  renderer.render(room.scene, camera);
  return {
    calls: renderer.info.render.calls - bare.calls,
    triangles: renderer.info.render.triangles - bare.triangles,
    roomCalls: bare.calls,
    roomTriangles: bare.triangles,
  };
}

void games.start(kind, controller.signal).then((value) => {
  result = value;
  console.log("round over", JSON.stringify(value));
});

Object.assign(window, {
  test: {
    advance(seconds: number) {
      for (let left = seconds; left > 1e-6; left -= 1 / 72) step(1 / 72);
      render();
    },
    shot() {
      render();
      renderer.getContext().finish();
      render();
      return renderer.domElement.toDataURL("image/png");
    },
    look,
    player,
    games,
    state: () => ({
      time,
      playing: games.playing,
      result,
      buzzes,
      spread: { ...spread, x: spread.count ? spread.x / spread.count : 0 },
    }),
    stats,
    renderSong,
  },
});

const bar = document.querySelector("#bar")!;
if (manual) render();
else {
  let previous = performance.now();
  renderer.domElement.addEventListener("click", () => void audio.resume());
  renderer.setAnimationLoop((now) => {
    step(Math.min((now - previous) / 1000, 0.05));
    previous = now;
    render();
    bar.textContent = `${time.toFixed(1)} s ${result ? JSON.stringify(result) : ""}`;
  });
}
(bar as HTMLElement).dataset.ready = "1";
