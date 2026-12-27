// The fitness rounds: out into the winter night, a start wherever the person is, and back to the table.
import { type Camera, Group, type Quaternion, Vector3, type WebGLRenderer } from "three";
import type { Frame, Games, Mate, RoundResult, Touch } from "../contracts";
import { createEffects } from "../sound/effects";
import { createMusic } from "../sound/music";
import type { Point } from "./area";
import { createArena } from "./arena";
import { createSwords } from "./blade";
import { createBladesRound } from "./blades";
import { createBurn } from "./burn";
import { createEnding } from "./ending";
import { createFibres } from "./fibres";
import { createFruitRound } from "./fruit/round";
import { createGate } from "./gate";
import { createHaptics } from "./haptics";
import { createImpacts } from "./impacts";
import { knitTexture, WOOL } from "./material";
import { createPoints } from "./points";
import { createSong, type Song } from "./songs";
import { createSquatsRound } from "./squats";
import { FURIOUS_FREAK, TRACKS, type Track } from "./tracks";
import type { Kit, Place, Play, Target } from "./types";
import { createVeil } from "./veil";

export type { Target } from "./types";

export interface GamesOptions {
  /** The page's audio context, resumed from a user gesture. */
  audio: AudioContext;
  /** To compile every material before the first round. */
  renderer?: WebGLRenderer;
  /** The play area outline in floor coordinates: `boundsGeometry` of a bounded-floor space. */
  playArea?(): ReadonlyArray<Point> | undefined;
  /** From the next frame the person is at the origin looking along -z, wherever they really are. */
  stand?(): void;
  /** The room returns around the real chair. */
  sit?(): void;
  /** For the buttons after a round. */
  touch?: Touch;
  /** Who dances beside the track. */
  mate?: Pick<Mate, "dance" | "cheer" | "root">;
  /** Comfort setting: true turns the widening of the lanes off. */
  gentle?(): boolean;
  /** Squat repetitions, 5 to 15. */
  reps?(): number;
}

export interface FlectenGames extends Games {
  /** What is in the air, for a synthetic player. */
  targets(into: Target[]): number;
  /** While that side has a sword: the turn whose -z runs along it. */
  holding(side: 0 | 1): Quaternion | undefined;
}

/** "enter", "turn" and "leave" change the world while the view is dark. */
type Phase = "idle" | "enter" | "gate" | "turn" | "play" | "result" | "leave";
const COUNT = 3;
/** How far a person may wander from their spot before the lanes come after them. */
const DRIFT = 0.35;

export function createGames(options: GamesOptions): FlectenGames {
  const map = knitTexture();
  const swords = createSwords();
  const fibres = createFibres();
  const music = createMusic(options.audio);
  const effects = createEffects(options.audio, music.effects);
  const haptics = createHaptics();
  const cheer = (): void => options.mate?.cheer();
  const points = createPoints(cheer);
  const arena = createArena(music.effects, cheer);
  const impacts = createImpacts(swords, effects, haptics, arena.object.position);
  const kit: Kit = {
    arena,
    points,
    swords,
    fibres,
    music,
    effects,
    impacts,
    buzz: haptics.buzz,
    cheer,
    gentle: () => options.gentle?.() ?? false,
  };
  const rounds: Record<RoundResult["kind"], Play> = {
    blades: createBladesRound(kit, map),
    toss: createFruitRound(kit),
    squats: createSquatsRound(kit, () => options.reps?.() ?? 10),
  };
  const gate = createGate();
  const ending = createEnding(map, options.touch);
  const burn = createBurn();
  const veil = createVeil();
  const stage = new Vector3();
  const group = new Group();
  group.add(arena.object, points.object, gate.object, ending.object, swords.object);
  group.add(impacts.object, fibres.object, veil.object);
  for (const round of Object.values(rounds)) {
    group.add(round.object);
    if (round.stage) group.add(round.stage);
  }

  let phase: Phase = "idle";
  let kind: RoundResult["kind"] = "blades";
  let play: Play = rounds.blades;
  let song: Song;
  let place: Place | undefined;
  /** The last round that was played to its end. */
  let finished: RoundResult | undefined;
  let resolve: ((result: RoundResult) => void) | undefined;
  let abort: (() => void) | undefined;
  let out = false;
  /** The world has been asked to turn; the next frame has the new pose. */
  let turned = false;
  let played = 0;
  /** Song position; negative during the count-in. */
  let at = 0;
  let drawn = 0;
  let waited = 0;
  let compiled = false;
  let counter = 0;
  /** 1 running, 0 stopped for a question. */
  let rate = 1;
  let frozen = false;
  /** The latest word from outside; the round follows it. */
  let question = false;
  let done = false;
  /** Seconds left of the count-in after a question. */
  let resume = 0;
  let buttons = true;

  const tally = (completed: boolean): RoundResult => ({
    kind,
    completed,
    seconds: Math.round(played),
    score: points.score,
    accuracy: points.accuracy,
    calories: Math.round(burn.calories),
  });

  /** Nothing of the round itself: between two rounds and on the way home. */
  const clear = (): void => {
    impacts.clear();
    play.clear();
    for (const round of Object.values(rounds)) {
      round.object.visible = false;
      if (round.stage) round.stage.visible = false;
    }
    arena.track(true);
    swords.object.visible = false;
    gate.object.visible = false;
    ending.object.visible = false;
    points.object.visible = false;
  };

  const away = (on: boolean): void => {
    out = on;
    arena.show(on);
    if (on) options.stand?.();
    else {
      options.sit?.();
      options.mate?.dance(undefined, 0);
      if (options.mate) options.mate.root.visible = true;
    }
  };

  const finish = (): void => {
    const over = resolve;
    if (!over) return;
    resolve = undefined;
    abort?.();
    phase = "idle";
    clear();
    if (out) away(false);
    veil.clear();
    music.stop();
    over(finished ?? tally(false));
  };

  const leave = (): void => {
    music.stop();
    phase = "leave";
  };

  /** The browser may hold the sound back; then the round keeps its own time. */
  const audible = (): boolean => options.audio.state === "running";
  /** A new one every round; squats need the slowest beat. */
  const track = (): Track => (kind === "squats" ? FURIOUS_FREAK : TRACKS[counter % TRACKS.length]!);

  const begin = (found: Place): void => {
    place = found;
    song = createSong(track());
    clear();
    arena.object.position.set(found.spot.x, 0, found.spot.z);
    points.object.position.copy(arena.object.position);
    points.hang(Boolean(play.stage));
    if (play.stage) {
      play.stage.visible = true;
      arena.track(false);
    }
    points.object.visible = true;
    arena.begin(song);
    music.load(song);
    points.reset();
    burn.reset();
    play.begin(found, song, counter++);
    play.object.visible = true;
    swords.object.visible = play.edge > 0;
    phase = "play";
    at = -COUNT * song.beat;
    rate = 1;
    frozen = false;
    resume = played = drawn = 0;
    effects.play("swell", 0.35);
    effects.play("tick", 0.8);
  };

  /** One tick on each whole beat that `left` crosses on its way to zero. */
  const countTick = (before: number, left: number): void => {
    const beats = Math.ceil(before / song.beat - 1e-6);
    if (beats > 0 && beats <= COUNT && left / song.beat <= beats - 1)
      effects.play("tick", 0.8, 0, beats === 1 ? 1.5 : 1);
  };

  /** The lanes follow slowly, and only past a step's worth, so ducking aside does not drag them. */
  const follow = (frame: Frame, to: Place): void => {
    const head = frame.head.position;
    const dx = head.x - to.spot.x;
    const dz = head.z - to.spot.z;
    const far = Math.hypot(dx, dz);
    if (far <= DRIFT) return;
    const k = (1 - DRIFT / far) * (1 - Math.exp(-frame.dt / 2));
    to.head.x = to.spot.x += dx * k;
    to.head.z = to.spot.z += dz * k;
  };

  const hold = (on: boolean): void => {
    frozen = on;
    if (on) music.hold(true);
    resume = on ? 0 : COUNT * song.beat;
  };

  const running = (frame: Frame): number => {
    if (question !== frozen) hold(question);
    let dt = 0;
    if (frozen) rate = Math.max(0, rate - frame.dt / 0.28);
    else if (resume > 0) {
      const left = resume - frame.dt;
      countTick(resume, left);
      resume = left;
      if (resume <= 0) music.hold(false);
    } else rate = Math.min(1, rate + frame.dt / 0.2);
    if (resume <= 0) dt = frame.dt * rate;
    if (at < 0 && dt > 0) countTick(-at, -at - dt);
    at += dt;
    if (dt > 0 && resume <= 0 && audible()) {
      // The round follows the music: gently while they are close, at once after a hiccup.
      const off = music.update(at) - at;
      at += Math.abs(off) > 0.08 ? off : off * 0.05;
    }
    played += dt;
    follow(frame, place!);
    if (at >= 0 && !frozen && resume <= 0) burn.update(frame);
    // The edges slide back while a question is open, so nothing gets cut by answering it.
    const edge = frozen ? 0 : resume > 0 ? 0.9 : 1;
    drawn += Math.max(-frame.dt * 4, Math.min(frame.dt * 2, edge - drawn));
    swords.update(frame, drawn, play.edge || 1, arena.object.position);
    play.update(frame, dt, at);
    // Nothing hangs in the air where the question's card comes; it is all back for the count-in.
    play.object.visible = !frozen;
    if (at >= play.over) {
      finished = tally(true);
      phase = "result";
      play.clear();
      play.object.visible = false;
      swords.object.visible = false;
      ending.begin(finished, points.best, frame.head);
      // The next one is there by the time they want another round.
      music.prepare(track());
      ending.object.visible = true;
    }
    return dt;
  };

  clear();
  veil.clear();

  return {
    group,
    holding: (side) => (swords.object.visible ? swords.list[side].turn : undefined),
    get playing() {
      return phase !== "idle";
    },
    get outside() {
      return out;
    },
    start(next, signal) {
      const idle: RoundResult = {
        kind: next,
        completed: false,
        score: 0,
        accuracy: 0,
        seconds: 0,
        calories: 0,
      };
      if (resolve || signal.aborted) return Promise.resolve(idle);
      kind = next;
      play = rounds[next];
      finished = place = undefined;
      played = waited = 0;
      done = turned = false;
      points.reset();
      burn.reset();
      buttons = true;
      phase = "enter";
      music.prepare(track());
      return new Promise((over) => {
        resolve = over;
        signal.addEventListener("abort", finish, { once: true });
        abort = () => signal.removeEventListener("abort", finish);
      });
    },
    signal(event) {
      if (event.type === "freeze") {
        question = event.frozen;
        // A headset that is off sends no frames, and the music must not run on without it.
        if (question && !frozen && phase === "play") hold(true);
        return;
      }
      if (event.type === "finished" && phase !== "idle") done = true;
      if (phase !== "play") return;
      const now = Math.max(0, at);
      if (event.type === "tests") {
        play.wave(event.passed ? "gold" : "coral");
        effects.play(
          event.passed ? "swell" : "soft",
          event.passed ? 0.5 : 0.7,
          0,
          event.passed ? 1 : 0.6,
        );
        if (place)
          fibres.burst(
            place.spot
              .clone()
              .setY(place.eye)
              .setZ(place.spot.z - 1.2),
            event.passed ? WOOL.gold : WOOL.coral,
            event.passed ? 50 : 16,
          );
      } else {
        // The next two-bar phrase, never less than a breath away.
        const close = Math.ceil((now + 1.5) / (8 * song.beat)) * 8 * song.beat;
        if (close >= play.over) return;
        play.close(close);
        music.close(close);
      }
    },
    update(frame: Frame, camera: Camera) {
      if (!compiled && options.renderer) {
        compiled = true;
        options.renderer.compile(group, camera);
        options.renderer.initTexture(map);
      }
      if (phase === "idle") return;
      haptics.update(frame);
      // B or Y stops at any moment.
      const down = frame.hands.some((h) => h.active && h.secondary);
      if (down && !buttons && phase !== "leave") leave();
      buttons = down;

      let dt = 0;
      const outline = options.playArea?.();
      if (phase === "enter") {
        if (veil.dark >= 1) {
          away(true);
          gate.open(kind, track());
          gate.object.visible = true;
          phase = "gate";
          waited = 0;
        }
      } else if (phase === "gate" && done) leave();
      else if (phase === "gate") {
        // The night is centred on them as soon as they are out in it.
        arena.object.position.set(frame.head.position.x, 0, frame.head.position.z);
        const ready = gate.update(frame, outline, question, () => {
          haptics.buzz(0, "tick");
          haptics.buzz(1, "tick");
          effects.play("tick", 0.45);
        });
        // Drawn at full length, so that the tilt can be seen and set.
        if (play.edge > 0) swords.tilt(frame);
        swords.update(frame, play.edge > 0 ? 1 : 0, 1);
        swords.object.visible = play.edge > 0;
        if (ready && (music.ready || !audible())) phase = "turn";
        else if (!question) {
          waited += frame.dt;
          if (waited > 90) leave();
        }
      } else if (phase === "turn") {
        if (turned) {
          turned = false;
          begin(gate.place(frame, outline));
        } else if (veil.dark >= 1) {
          // Once more, so that the track points exactly where they look now.
          options.stand?.();
          turned = true;
        }
      } else if (phase === "play") dt = running(frame);
      else if (phase === "result") {
        at += frame.dt;
        const choice = question ? "back" : ending.update(frame, kit, done);
        if (choice === "again" && (music.ready || !audible())) phase = "turn";
        else if (choice === "back") leave();
      } else if (veil.dark >= 1) {
        if (out) {
          clear();
          away(false);
        }
      }

      // Snow in the face, and everything that is touched, answer in the frame it happens.
      // Among fruit a smaller flash, which leaves what is to be cut in view.
      impacts.update(frame, phase === "play" && !frozen, play.stage ? 0.5 : 1);
      const dark = phase === "enter" || phase === "turn" || (phase === "leave" && out);
      veil.update(frame.dt, dark ? 1 : impacts.dim, phase === "turn" ? 0.12 : 0.25);
      if (phase === "leave" && !out && veil.dark <= 0) return finish();
      if (!out) return;
      arena.hold(phase === "play" && question);
      arena.update(frame, dt, phase === "gate" ? 0 : at);
      points.update(dt);
      fibres.update(phase === "play" ? dt : frame.dt);
      options.mate?.dance(stage.copy(arena.mound).add(arena.object.position), arena.beat);
      // The score and the teammate go dark with the lamps.
      if (options.mate) options.mate.root.visible = !arena.black;
      if (phase === "play") points.object.visible = !arena.black;
    },
    targets: (into) => (phase === "play" ? play.targets(into) : 0),
  };
}
