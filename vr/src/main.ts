import { type Object3D, PerspectiveCamera, WebGLRenderer } from "three";
import { collectMaterials, createAgent, daemonTransport } from "./client";
import type { Frame } from "./contracts";
import { createDesk, setAudio } from "./desk";
import { createDesktopLook } from "./desktop";
import { createGames } from "./games";
import { createHands, createTouch } from "./hands";
import { createPlaces } from "./places";
import { createRoom } from "./room";
import { applyLook } from "./room/look";
import { createDirector } from "./session/director";
import { createHeadset } from "./session/headset";
import { createLanding } from "./session/landing";
import { ambience } from "./sound/ambience";
import { createStage } from "./stage/host";
import { createStats } from "./stats";
import { language, t } from "./text";
import { createVoice } from "./voice";
import { createWalk } from "./walk";
import { createWhip } from "./whip";

/** How long someone breathes hard after a round, so pauses do not end their sentences. */
const WINDED_SECONDS = 90;

/** Is this a part of something the stage shows? Its things carry their id. */
function staged(part: Object3D | null): boolean {
  for (; part; part = part.parent) if (part.userData.stageId !== undefined) return true;
  return false;
}

const query = new URLSearchParams(location.search);
if (import.meta.env.DEV && query.has("emulate")) {
  const { XRDevice, metaQuest2 } = await import("iwer");
  const device = new XRDevice(metaQuest2);
  // Desktop Chrome has its own empty navigator.xr, which would otherwise win.
  device.installRuntime({ forceInstall: true });
  Object.assign(window, { xrDevice: device });
}
const transport =
  import.meta.env.DEV && query.has("scripted")
    ? (await import("./client/fake")).fakeTransport()
    : daemonTransport();

const renderer = new WebGLRenderer({ antialias: true, powerPreference: "high-performance" });
renderer.setPixelRatio(Math.min(devicePixelRatio, 2));
renderer.setSize(innerWidth, innerHeight);
applyLook(renderer);
renderer.xr.enabled = true;
renderer.xr.setFoveation(0.7);
document.body.prepend(renderer.domElement);

const camera = new PerspectiveCamera(62, innerWidth / innerHeight, 0.05, 150);
const desktop = createDesktopLook(camera);
const headset = createHeadset(renderer);
const audio = new AudioContext({ latencyHint: "interactive" });
const room = createRoom({ mascot: query.get("mascot") ?? "star" });
const { hands, update: updateHands, holding } = createHands(renderer, room.scene);
const touch = createTouch({
  holding: (side) =>
    (whip.holding(side) ?? games.holding(side)) !== undefined || places.holding(side),
  away: () => (games.playing ? room.table : undefined),
});
const agent = createAgent(transport);
const games = createGames({
  audio,
  renderer,
  playArea: headset.playArea,
  stand: headset.stand,
  sit: headset.sit,
  touch,
  mate: room.mate,
});
const walk = createWalk({
  headset,
  touch,
  seat: room.mate.root.position,
  off: () => games.playing || !renderer.xr.isPresenting,
  still: () => places.away || places.moving,
});
room.scene.add(games.group, touch.object, walk.object);

const desk = createDesk({
  surface: room.stageAnchor,
  scene: room.scene,
  agent,
  touch,
  async play(kind) {
    // Rounds start only in the room.
    if (places.away || places.moving) throw new Error("not in the room");
    desk.setPlaying(true);
    try {
      return await games.start(kind, session.signal);
    } finally {
      desk.setPlaying(false);
      voice.winded(WINDED_SECONDS);
    }
  },
  stopped: () => director.clear(),
});
const voice = createVoice(agent, {
  mouth: room.mate.mouth,
  head: camera,
  caption: desk.caption,
  present: () => renderer.xr.isPresenting,
});
desk.listenTo(voice);

let spokenLanguage: string = language();
voice.on((event) => {
  if (event.type === "heard" && event.language) spokenLanguage = event.language;
});
const stage = createStage({
  anchor: room.stageAnchor,
  say: (text, signal) => voice.say(text, { signal, language: spokenLanguage, written: true }),
  shadowDirty: room.shadowDirty,
  lookAt: room.mate.lookAt,
});
// A scene on the table is pointed at and pressed with the same laser as the buttons.
touch.add({
  object: room.stageAnchor,
  cast: (ray) =>
    stage.showing
      ? ray.intersectObjects(room.stageAnchor.children, true).find((hit) => staged(hit.object))
          ?.distance
      : undefined,
  press: (hand) => stage.touch(touch.raycaster, hand),
});
const director = createDirector({
  agent,
  voice,
  room,
  stage,
  games,
  // What the teammate shows waits until the person is back in the room.
  desk: {
    get menuOpen() {
      return desk.menuOpen || places.away;
    },
  },
  materials: collectMaterials,
  language: () => spokenLanguage,
  present: () => renderer.xr.isPresenting,
});

for (const item of [...room.touchables, room.mate.turnable]) touch.add(item);
const whip = createWhip({
  audio,
  surface: room.stageAnchor,
  secrets: room.secrets,
  project: () => agent.current().project?.path ?? "",
  mate: room.mate,
  message: (key, found, all) =>
    desk.caption(
      key === "owned"
        ? t("You have found the whip.")
        : t("Secret {found} of {all}", { found, all }),
    ),
  hit() {
    void agent.hurry(
      t(
        "Do not get stuck on tests. Do everything right, rationally and as fast as possible: check what you changed once and finish.",
      ),
    );
    void voice.say(t("All right, I will hurry."));
  },
});
room.onSecret(whip.found);
room.scene.add(whip.group);

const places = createPlaces({
  agent,
  touch,
  renderer,
  room,
  audio,
  home: () => headset.home(true),
  voice,
  busy: () => games.playing,
  opened(chat, title) {
    director.clear();
    desk.opened(chat, title);
  },
  caption: desk.caption,
  whip,
});
room.scene.add(places.object);

let session = new AbortController();
let started = false;
const landing = createLanding(async (stream) => {
  // Sound needs the same tap that opens the session.
  void audio.resume();
  await headset.enter();
  if (started) return;
  started = true;
  ambience.start(audio);
  setAudio(audio);
  room.mate.play("wave");
  await voice.start(audio, stream);
  await agent.start();
});
renderer.xr.addEventListener("sessionstart", () => {
  session = new AbortController();
  landing.show(false);
  // Only the room listens.
  voice.mute(places.away);
  void audio.resume();
  const xr = renderer.xr.getSession();
  xr?.addEventListener("visibilitychange", () =>
    director.covered(xr.visibilityState !== "visible"),
  );
});
renderer.xr.addEventListener("sessionend", () => {
  session.abort();
  director.covered(false);
  landing.show(true);
  // Nobody is listening any more, and nobody expects to be heard.
  voice.mute(true);
  voice.hush();
  void audio.suspend();
  desktop.reset();
  renderer.setSize(innerWidth, innerHeight);
});

const stats = createStats(renderer);
const frame: Frame = {
  time: 0,
  dt: 0,
  head: { position: camera.position, quaternion: camera.quaternion },
  hands,
  away: 0,
};
let previous = 0;

renderer.setAnimationLoop((now, xrFrame) => {
  frame.dt = Math.min((now - previous) / 1000, 0.05);
  previous = now;
  frame.time += frame.dt;
  if (xrFrame) headset.update(xrFrame);
  else desktop.update(frame.dt);
  updateHands();
  touch.update(frame);
  // The table stands still while nobody is at it, so no round starts and no scene plays.
  if (!places.away && !places.moving) {
    desk.update(frame);
    stage.update(frame);
  }
  games.update(frame, camera);
  walk.update(frame);
  places.update(frame);
  frame.away = games.outside ? 1 : 0;
  voice.update();
  room.update(frame);
  whip.update(frame, games.playing || desk.busy || places.away);
  // The whip rests on the table, and the table is not out there.
  if (games.outside || places.away) whip.group.visible = false;
  for (const side of [0, 1] as const) holding(side, whip.holding(side) ?? games.holding(side));
  renderer.render(room.scene, camera);
  stats.frame(now);
});

window.addEventListener("resize", () => {
  if (renderer.xr.isPresenting) return;
  camera.aspect = innerWidth / innerHeight;
  camera.updateProjectionMatrix();
  renderer.setSize(innerWidth, innerHeight);
});

Promise.all([room.ready, places.ready])
  .then(() => renderer.compileAsync(room.scene, camera))
  .then(landing.ready)
  .catch(landing.failed);

if (import.meta.env.DEV)
  Object.assign(window, {
    debug: {
      camera,
      renderer,
      room,
      games,
      stage,
      desk,
      agent,
      voice,
      stats,
      frame,
      whip,
      touch,
      headset,
      places,
    },
  });
