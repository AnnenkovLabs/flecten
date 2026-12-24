/** The three places of the house, the doors between them, and what changes with the place. */
import { Group, type WebGLRenderer } from "three";
import type { VrAgent } from "../client/types";
import type { AgentEvent, Frame, Touch, Voice } from "../contracts";
import { tap } from "../desk/sound";
import type { EveningRoom } from "../room";
import { CHAIR_Z } from "../room/layout";
import { ROOM_DOOR } from "../room/statics";
import { createTag, INK, SANS, wrap } from "../surface";
import { t } from "../text";
import { createShade } from "../walk/shade";
import type { Whip } from "../whip";
import { createDoor, createSign, type Door, OPENING } from "./door";
import { createHall, type HallProject } from "./hall";
import { createJourney, type Trip, type Where } from "./journey";
import { createLibrary } from "./library";
import { createShell } from "./shell";
import { createSlices } from "./slices";
import { createCreak } from "./sounds";
import { createSquatWatch, SQUATS } from "./squat-watch";

/** A book has come out of its row, or settled into it. */
const BOOK = 0.35;

export interface PlacesOptions {
  agent: VrAgent;
  touch: Touch;
  renderer: WebGLRenderer;
  room: EveningRoom;
  audio: AudioContext;
  /** The person stands or sits in the middle of the new place, facing it as they faced the desk. */
  home(): void;
  voice: Pick<Voice, "mute" | "hush" | "say">;
  /** A round runs: the doors stay shut. */
  busy(): boolean;
  /** Another chat is open: the table forgets the last one. */
  opened(chat: string, title: string): void;
  /** Words on the table of the room. */
  caption(text: string): void;
  /** Earned here by ten squats, for the project of this library. */
  whip: Pick<Whip, "owned" | "earn">;
}

export interface Places {
  /** Add it to the scene. */
  object: Group;
  ready: Promise<void>;
  readonly at: Where;
  /** The person is in the hall or the library. */
  readonly away: boolean;
  /** A door or a book is taking them somewhere. */
  readonly moving: boolean;
  /** That hand carries the blank book. */
  holding(side: 0 | 1): boolean;
  update(frame: Frame): void;
}

export function createPlaces(options: PlacesOptions): Places {
  const { agent, touch, room, voice, renderer, whip } = options;
  const object = new Group();
  const creak = createCreak(options.audio);
  const slices = createSlices();
  const time = { value: 0 };
  const shade = createShade();
  const squats = createSquatWatch();
  let shown: Where = "room";
  let online = false;
  let entered = false;
  let greeted = false;
  /** The last open of a project failed, so nothing is connected. */
  let broken = false;
  const waiting = new Set<string>();

  const journey = createJourney({ arrive, stayed: shut });
  const hallShell = createShell("hall");
  const libraryShell = createShell("library");
  const hall = createHall({ shell: hallShell, touch, slices, creak, time, choose });
  const library = createLibrary({
    shell: libraryShell,
    touch,
    slices,
    agent,
    creak,
    time,
    open: (chat) => enter(chat.id, chat.title),
    fresh: () => enter(undefined, ""),
    leave(door) {
      if (toHall(OPENING)) door.open();
    },
  });
  hall.group.position.z = library.group.position.z = CHAIR_Z;
  hall.group.visible = library.group.visible = false;

  const roomDoor = createDoor({
    at: ROOM_DOOR,
    leaf: room.door,
    touch,
    sign: createSign({ width: 300, height: 84, size: 40, y: 0, text: () => t("Library") }),
    creak,
    press: () => leaveRoom(roomDoor),
  });
  room.inside.add(roomDoor.object);

  let words = "";
  let left = 0;
  const notice = createTag({
    width: 300,
    height: 62,
    paint({ g, w, h }) {
      g.font = `800 17px ${SANS}`;
      g.fillStyle = INK;
      g.textAlign = "center";
      g.textBaseline = "middle";
      const rows = wrap(g, words, w - 24, 2);
      rows.forEach((row, i) => {
        g.fillText(row, w / 2, h / 2 + 1 + (i - (rows.length - 1) / 2) * 21);
      });
    },
  });
  notice.object.position.set(0, 1.08, CHAIR_Z - 0.75);
  notice.object.visible = false;
  object.add(hall.group, library.group, notice.object, shade.object);

  function show(text: string): void {
    words = text;
    left = 5;
    notice.redraw();
    notice.object.visible = true;
  }

  /** In the hall and the library: news on a tag and aloud. */
  function tell(text: string): void {
    show(text);
    void voice.say(text);
  }

  function squatted(count: number): void {
    tap("wood", 0.8, 0.7 + count * 0.06);
    if (count < SQUATS) {
      show(`${count} / ${SQUATS}`);
      return;
    }
    whip.earn();
    tell(t("You have found the whip."));
  }

  function shut(): void {
    hall.shut();
    library.shut();
    roomDoor.shut();
  }

  function arrive(to: Where): void {
    const away = to !== "room";
    room.away(away);
    hall.group.visible = to === "hall";
    library.group.visible = to === "library";
    voice.mute(away);
    if (away && shown === "room") voice.hush();
    shown = to;
    shut();
    left = 0;
    notice.object.visible = false;
    options.home();
    if (away || greeted) return;
    greeted = true;
    room.mate.play("wave");
  }

  const go = (trip: Trip): boolean => !options.busy() && journey.go(trip);

  function toHall(lead: number): boolean {
    return go({
      to: "hall",
      lead,
      async job() {
        await places.ready;
        hall.load(await agent.projects(), agent.current().project?.path);
        await slices.done();
      },
      failed: () => tell(t("Could not connect to your computer.")),
    });
  }

  const projectName = (): string => {
    const open = agent.current().project;
    return open ? open.name || t("Without a project") : "";
  };

  function choose(project: HallProject, door: Door): void {
    const gone = go({
      to: "library",
      lead: OPENING,
      async job() {
        // A project that is open and connected is not opened again: its chat goes on as it is.
        if (broken || !online || agent.current().project?.path !== project.path) {
          broken = true;
          await agent.open(project.path);
          broken = false;
          options.opened(agent.current().chat, "");
        }
        await library.open(projectName());
      },
      failed: () => tell(t("That project did not open.")),
    });
    if (gone) door.open();
  }

  function enter(chat: string | undefined, title: string): boolean {
    return go({
      to: "room",
      lead: BOOK,
      async job() {
        if (chat !== undefined && chat === agent.current().chat) return;
        await agent.openChat(chat);
        options.opened(agent.current().chat, title);
      },
      failed: () => tell(t("That chat did not open.")),
    });
  }

  function leaveRoom(door: Door): void {
    const gone = go({
      to: "library",
      lead: OPENING,
      job: () => library.open(projectName()),
      failed: () => options.caption(t("Could not connect to your computer.")),
    });
    if (gone) door.open();
  }

  agent.on((event: AgentEvent) => {
    switch (event.type) {
      case "connection":
        online = event.state === "online";
        // The session starts in the hall; until there is a connection it stays at the desk.
        if (online && !entered) entered = toHall(0);
        break;
      case "card":
        waiting.add(event.card.id);
        library.asking(agent.current().chat);
        break;
      case "card.closed":
        if (waiting.delete(event.id) && !waiting.size) library.asking(undefined);
        break;
      case "sentence":
        // The teammate is in the other room.
        if (shown !== "room") voice.hush();
        break;
    }
  });

  const places: Places = {
    object,
    ready: Promise.all([hallShell.ready, libraryShell.ready]).then(() => {
      for (const { light } of [hallShell, libraryShell])
        for (const map of [light.mapA, light.mapB, light.mapDir]) renderer.initTexture(map.value);
      renderer.initTexture(library.atlas);
    }),
    get at() {
      return shown;
    },
    get away() {
      return shown !== "room";
    },
    get moving() {
      return journey.moving;
    },
    holding: (side) => shown === "library" && library.holding(side),
    update(frame) {
      time.value = frame.time;
      shade.set(journey.update(frame.dt), 0);
      slices.run();
      hall.update(frame.dt);
      const inLibrary = shown === "library" && !journey.moving;
      library.update(frame, inLibrary);
      if (inLibrary && !whip.owned) {
        const count = squats.update(frame.head.position.y, frame.dt);
        if (count) squatted(count);
      } else squats.reset();
      roomDoor.update(frame.dt);
      if (left <= 0) return;
      left -= frame.dt;
      if (left <= 0) notice.object.visible = false;
    },
  };
  return places;
}
