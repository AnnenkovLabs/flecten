/** The hall: one door for every project, six to a page. */
import { Group, type Mesh } from "three";
import type { Touch } from "../contracts";
import { plank } from "../desk/materials";
import { tap } from "../desk/sound";
import { halos } from "../room/glow";
import { type Button, createButton } from "../surface";
import { t } from "../text";
import { createDoor, createSign, type Door } from "./door";
import { bulbs, lampGlass, snowWindow } from "./effects";
import {
  DOOR_ORDER,
  DOORS,
  doorSpot,
  HALL_BULBS,
  HALL_LAMP,
  HALL_WINDOW,
  lanternAt,
} from "./hall-statics";
import type { Shell } from "./shell";
import type { Slices } from "./slices";

export interface HallProject {
  path: string;
  name: string;
}

export interface Hall {
  group: Group;
  /** Hangs the names on the doors, the project opened last in the middle. */
  load(projects: ReadonlyArray<HallProject>, last: string | undefined): void;
  shut(): void;
  update(dt: number): void;
}

export function createHall(options: {
  shell: Shell;
  touch: Touch;
  slices: Slices;
  creak(): void;
  time: { value: number };
  choose(project: HallProject, door: Door): void;
}): Hall {
  const { shell, touch, slices } = options;
  const { group } = shell;
  let projects: ReadonlyArray<HallProject> = [];
  let page = 0;

  const places = Array.from({ length: DOORS }, (_, i) => {
    let project: HallProject | undefined;
    const sign = createSign({
      width: 350,
      height: 128,
      size: 42,
      y: 1.42,
      text: () => (project ? project.name || t("Without a project") : ""),
    });
    const door = createDoor({
      at: doorSpot(i),
      leaf: shell.loose.get(`leaf${i}`)!,
      touch,
      sign,
      creak: options.creak,
      press: () => project && options.choose(project, door),
    });
    group.add(door.object);
    const wreath = shell.loose.get(`wreath${i}`) as Mesh;
    group.add(wreath);
    return {
      door,
      set(next: HallProject | undefined): void {
        project = next;
        door.show(next !== undefined);
        wreath.visible = next === undefined;
        if (next) sign.redraw();
      },
    };
  });

  const middle = DOOR_ORDER[0];
  const time = options.time;
  const window = snowWindow(HALL_WINDOW.radius, time);
  window.position.set(HALL_WINDOW.at[0], HALL_WINDOW.at[1], HALL_WINDOW.at[2] - 0.012);
  const lanterns = places.map((_, i) => ({
    at: lanternAt(i),
    kind: "lantern" as const,
    level: i === middle ? 1.15 : 0.7,
  }));
  group.add(
    window,
    lampGlass([...lanterns, { at: HALL_LAMP, kind: "shade", level: 0.92 }]),
    bulbs(HALL_BULBS),
    halos(
      [
        ...lanterns.map(({ at, level }, i) => ({
          at,
          size: i === middle ? 0.62 : 0.34,
          color: 0xff9a40,
          strength: (i === middle ? 0.3 : 0.14) * level,
        })),
        { at: HALL_LAMP, size: 1, color: 0xff8a3a, strength: 0.1 },
        ...HALL_BULBS.filter((_, i) => i % 2 === 0).map((at) => ({
          at,
          size: 0.13,
          color: 0xffa24e,
          strength: 0.3,
        })),
      ],
      { value: 1 },
      { value: 1 },
    ),
  );

  // More than six projects: two wool buttons on a low rail, within reach of the chair.
  const rail = new Group();
  rail.position.set(0, 0.8, -0.5);
  const paged = (label: () => string, x: number, step: number) => {
    const button = createButton({
      label: label(),
      width: 168,
      height: 46,
      tone: "plum",
      touch,
      tap: () => tap("wood", 0.5),
      onPress: () => turn(page + step),
    });
    button.object.position.set(x, 0.035, 0.004);
    button.object.rotation.x = -0.55;
    rail.add(button.object);
    return { button, label };
  };
  const buttons: ReadonlyArray<{ button: Button; label(): string }> = [
    paged(() => t("Back"), -0.14, -1),
    paged(() => t("More projects"), 0.14, 1),
  ];
  const bar = plank(0.5, 0.022, 0.05);
  const post = plank(0.035, 0.8, 0.035);
  post.position.y = -0.4;
  const foot = plank(0.24, 0.028, 0.16);
  foot.position.y = -0.786;
  rail.add(bar, post, foot);
  group.add(rail);

  const pages = () => Math.max(1, Math.ceil(projects.length / DOORS));

  function turn(to: number): void {
    page = Math.max(0, Math.min(pages() - 1, to));
    const shown = projects.slice(page * DOORS, (page + 1) * DOORS);
    places.forEach((_, i) => {
      slices.add(() => places[DOOR_ORDER[i]!]!.set(shown[i]));
    });
    rail.visible = pages() > 1;
    buttons[0]!.button.object.visible = page > 0;
    buttons[1]!.button.object.visible = page < pages() - 1;
  }

  return {
    group,
    load(next, last) {
      // The one opened last comes first, which is the middle door.
      projects = [...next].sort((a, b) => Number(b.path === last) - Number(a.path === last));
      for (const { button, label } of buttons) button.setLabel(label());
      turn(0);
    },
    shut() {
      for (const { door } of places) door.shut();
    },
    update(dt) {
      for (const { door } of places) door.update(dt);
    },
  };
}
