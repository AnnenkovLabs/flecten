/** The library of one project: its chats on the shelves, the blank book on the table, the door back. */
import { Box3, Color, Group, Matrix4, Mesh, Quaternion, Ray, Vector3 } from "three";
import type { ChatRow, VrAgent } from "../client/types";
import type { Frame, Touch } from "../contracts";
import { tap } from "../desk/sound";
import { halos } from "../room/glow";
import { CHAIR_Z } from "../room/layout";
import { createButton, createTag, INK, SANS } from "../surface";
import { language, t } from "../text";
import { createBlank } from "./books";
import { createAtlas, FELTS } from "./covers";
import { createDoor, createSign, type Door } from "./door";
import { dustPuff, lampGlass, snowWindow } from "./effects";
import {
  BLANK_DEPTH,
  BLANK_REST,
  BOOK,
  bookSpot,
  LIBRARY_DOOR,
  LIBRARY_LAMP,
  LIBRARY_WINDOW,
  labelSpot,
} from "./library-statics";
import { createNewBook } from "./new-book";
import { type Shelved, shelve, whenOf } from "./periods";
import { bookMatrix, createShelf, PAGE } from "./shelf";
import type { Shell } from "./shell";
import type { Slices } from "./slices";

/** How often the lamps of working chats are looked at again, seconds. */
const REFRESH = 5;

export function createLibrary(options: {
  shell: Shell;
  touch: Touch;
  slices: Slices;
  agent: VrAgent;
  creak(): void;
  time: { value: number };
  /** Both answer false when the person cannot leave just now. */
  open(chat: { id: string; title: string }): boolean;
  fresh(): boolean;
  leave(door: Door): void;
}) {
  const { shell, touch, slices, agent } = options;
  const { group } = shell;
  const atlas = createAtlas();
  const shelf = createShelf({ touch, atlas, press: options.open });
  const dust = dustPuff();

  // The blank book, of light amber felt, with its tag.
  atlas.paint(0, { felt: "#efc385", ink: FELTS[0].ink }, "");
  const blank = createBlank(BOOK.width, BOOK.height, BLANK_DEPTH);
  const table = {
    position: new Vector3(...BLANK_REST.position),
    quaternion: new Quaternion().setFromAxisAngle(new Vector3(1, 0, 0), BLANK_REST.tilt),
  };
  const spot = bookSpot(0);
  const slot = {
    position: new Vector3(spot.x, spot.y, spot.z),
    quaternion: new Quaternion().setFromRotationMatrix(bookMatrix(0)),
  };
  const tag = createTag({
    width: 128,
    height: 40,
    paint({ g, w, h }) {
      g.font = `800 17px ${SANS}`;
      g.fillStyle = INK;
      g.textAlign = "center";
      g.textBaseline = "middle";
      g.fillText(t("New chat"), w / 2 + 2, h / 2 + 1, w - 14);
    },
  });
  tag.object.position.set(0.008, -0.038, BLANK_DEPTH / 2 + 0.004);
  const held = new Group();
  held.add(new Mesh(blank, shelf.material), tag.object);

  const book = createNewBook({
    table,
    slot,
    origin: new Vector3(0, 0, CHAIR_Z),
    landed() {
      dust.burst(slot.position.x, slot.position.y, slot.position.z + 0.02);
      tap("wood", 0.9, 0.55);
      if (!options.fresh()) book.reset();
    },
  });
  const local = new Ray();
  const box = new Box3(
    new Vector3(-BOOK.width / 2, -BOOK.height / 2, -BLANK_DEPTH / 2),
    new Vector3(BOOK.width / 2, BOOK.height / 2, BLANK_DEPTH / 2),
  );
  const inverse = held.matrixWorld.clone();
  const point = new Vector3();
  touch.add({
    object: held,
    cast({ ray }) {
      if (book.state !== "table") return undefined;
      local.copy(ray).applyMatrix4(inverse.copy(held.matrixWorld).invert());
      if (!local.intersectBox(box, point)) return undefined;
      return point.applyMatrix4(held.matrixWorld).distanceTo(ray.origin);
    },
    press(hand) {
      book.press(hand);
      if (book.state === "flying") tap("slide", 0.6);
    },
  });

  let project = "";
  const name = createSign({ width: 290, height: 62, size: 22, y: 0, text: () => project });
  name.object.position.set(0, 1.715, -1.165);

  const door = createDoor({
    at: LIBRARY_DOOR,
    leaf: shell.loose.get("leaf0")!,
    touch,
    sign: createSign({ width: 250, height: 70, size: 30, y: 0, text: () => t("Projects") }),
    creak: options.creak,
    press: () => options.leave(door),
  });

  let offset = 0;
  /** Where the newer pages began: a page holds as many chats as its shelves happen to take. */
  let trail: number[] = [];
  let more = false;
  let asking: string | undefined;
  let shelved: Shelved = shelve([], new Date(), true);
  let asked = 0;
  let loading = false;
  let since = 0;

  // On the edge of every shelf, at its left end: the stretch of time that stands there.
  const labels = shelved.rows.map((_, row) => {
    const label = createTag({
      width: 150,
      height: 38,
      paint({ g, w, h }) {
        const period = shelved.rows[row];
        if (!period) return;
        g.font = `800 22px ${SANS}`;
        g.fillStyle = INK;
        g.textAlign = "center";
        g.textBaseline = "middle";
        g.fillText(t(period), w / 2, h / 2 + 1, w - 18);
      },
    });
    const at = labelSpot(row);
    label.object.position.set(at.x, at.y, at.z);
    label.object.rotation.y = at.yaw;
    // As large as the gap between a board and the books under it.
    label.object.scale.multiplyScalar(1.4);
    group.add(label.object);
    return label;
  });
  const paged = (label: () => string, x: number, turn: () => Promise<void>) => {
    const button = createButton({
      label: label(),
      width: 104,
      height: 40,
      tone: "plum",
      touch,
      tap: () => tap("wood", 0.5),
      onPress: () => void turn().catch(() => {}),
    });
    // Nearer than the blank book, so that the ray of either hand passes in front of it.
    button.object.position.set(x, 0.828, -0.26);
    button.object.rotation.x = -0.95;
    button.object.visible = false;
    return { button, label };
  };
  const newer = paged(
    () => t("Newer"),
    -0.165,
    () => load(trail.at(-1) ?? 0, trail.slice(0, -1)),
  );
  const older = paged(
    () => t("Older"),
    0.165,
    () => load(offset + shelved.used, [...trail, offset]),
  );

  const lantern = { at: LIBRARY_LAMP, kind: "shade", level: 0.9 } as const;
  const window = snowWindow(LIBRARY_WINDOW.radius, options.time);
  window.position.set(...LIBRARY_WINDOW.at);
  window.rotation.y = LIBRARY_WINDOW.yaw;
  group.add(
    shelf.object,
    held,
    dust.object,
    name.object,
    door.object,
    newer.button.object,
    older.button.object,
    window,
    lampGlass([lantern]),
    halos(
      [{ at: LIBRARY_LAMP, size: 0.85, color: 0xff8a3a, strength: 0.1 }],
      { value: 1 },
      { value: 1 },
    ),
  );

  const lamp = (chat: ChatRow) => (chat.id === asking ? "asks" : chat.running ? "work" : undefined);

  /** Puts the chats on the shelf, a cover a slice. */
  function arrange(): void {
    const now = new Date();
    for (let i = 1; i <= PAGE; i++) {
      slices.add(() => {
        const chat = shelved.places[i];
        shelf.set(
          i,
          chat && {
            id: chat.id,
            title: chat.title || t("New chat"),
            when: whenOf(chat.updated, now, language()),
          },
          chat && lamp(chat),
        );
      });
    }
    slices.add(shelf.commit);
    labels.forEach((label, row) => {
      label.object.visible = shelved.rows[row] !== undefined;
      label.redraw();
    });
  }

  async function load(from: number, newerPages: number[]): Promise<void> {
    const mine = ++asked;
    loading = true;
    try {
      const found = await agent.findChats("", from);
      // A later request has been made meanwhile.
      if (mine !== asked) return;
      offset = from;
      trail = newerPages;
      shelved = shelve(found.chats, new Date(), from === 0);
      more = found.more || found.chats.length > shelved.used;
      newer.button.object.visible = offset > 0;
      older.button.object.visible = more;
      since = 0;
      arrange();
      await slices.done();
    } finally {
      if (mine === asked) loading = false;
    }
  }

  let hands: Frame["hands"] | undefined;

  return {
    group,
    atlas: atlas.texture,
    book,
    /** Fetches the newest chats and paints their covers. */
    open(title: string): Promise<void> {
      project = title;
      name.redraw();
      for (const { button, label } of [newer, older]) button.setLabel(label());
      tag.redraw();
      return load(0, []);
    },
    /** The agent of this chat waits for an answer. */
    asking(chat: string | undefined): void {
      asking = chat;
      arrange();
    },
    shut(): void {
      shelf.shut();
      book.reset();
      door.shut();
    },
    holding(side: 0 | 1): boolean {
      return hands !== undefined && book.holder === hands[side];
    },
    /** `here`: the person is in the library and not on the way out. */
    update(frame: Frame, here: boolean): void {
      hands = frame.hands;
      if (here) {
        book.update(frame.hands, frame.dt);
        since += frame.dt;
        if (since >= REFRESH && !loading) {
          since = 0;
          void load(offset, trail).catch(() => {});
        }
      }
      held.position.copy(book.position);
      held.quaternion.copy(book.quaternion);
      shelf.outline(book.state === "shelved" ? 0 : 0.8 + 0.2 * Math.sin(frame.time * 2.4));
      shelf.update(frame.dt);
      door.update(frame.dt);
      dust.update(frame.dt);
    },
  };
}
export type Library = ReturnType<typeof createLibrary>;
