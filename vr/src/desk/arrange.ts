import { type Group, type Object3D, Vector3 } from "three";
import type { Frame } from "../contracts";
import type { createCaption } from "./caption";
import type { Cards } from "./cards";
import type { Keyboard } from "./keyboard";
import type { Menu } from "./menu";
import { face } from "./place";
import type { Slip } from "./slip";

/** Above the notebook and above the tags: nothing that opens reaches there. */
const RIGHT = [0.36, 0.34, 0.06] as const;
const LEFT = [-0.37, 0.27, 0.22] as const;

interface Arranged {
  root: Group;
  /** The world, for what must not move with the table. */
  scene: Object3D;
  /** Holders of the cards and the caption: one flies into the room, one is put away. */
  spot: Group;
  captionSpot: Group;
  caption: ReturnType<typeof createCaption>;
  slip: Slip;
  tab: Group;
  cards: Cards;
  menu: Menu;
  keyboard: Keyboard;
}

/** The card, the menu, what the person said and the teammate's caption never lie over each other. */
export function createArrange(parts: Arranged) {
  const { root, scene, spot, captionSpot, caption, slip, tab, cards, menu, keyboard } = parts;
  const forward = new Vector3();
  let floating = false;
  let menuOut = false;
  let keysOut = false;

  function arrange(): void {
    const card = cards.current !== undefined;
    keysOut = keyboard.shown;
    menuOut = menu.shown;
    const aside = keysOut || menuOut;
    captionSpot.visible = !card;
    caption.shadow.visible = !aside;
    if (aside) face(captionSpot, ...RIGHT);
    else face(captionSpot, 0, 0, 0.02);
    if (card || menuOut) face(slip.object, ...LEFT);
    else if (keysOut) face(slip.object, 0, 0.16, 0.12);
    else face(slip.object, 0, 0, 0.3);
    // The tab stands aside while the keys are out.
    if (keysOut) tab.position.set(0.29, 0, 0.405);
    else tab.position.set(0, 0, 0.39);
    if (!floating) spot.position.set(0, keysOut ? 0.16 : 0, keysOut ? -0.18 : 0);
  }

  return {
    arrange,
    /** Something opened or closed since the last time. */
    get stale(): boolean {
      return menu.shown !== menuOut || keyboard.shown !== keysOut;
    },
    /** The menu came up since the last time. */
    get menuCame(): boolean {
      return menu.shown && !menuOut;
    },
    get floating(): boolean {
      return floating;
    },
    /** During a round the table is far away, so a card comes up in front of the head, once. */
    place(head: Frame["head"], playing: boolean): void {
      floating = playing && cards.current !== undefined;
      if (floating) {
        forward.set(0, 0, -1).applyQuaternion(head.quaternion).setY(0).normalize();
        spot.position.copy(head.position).addScaledVector(forward, 0.55);
        spot.position.y -= 0.15;
        spot.rotation.set(0, Math.atan2(-forward.x, -forward.z), 0);
        scene.add(spot);
      } else {
        spot.rotation.set(0, 0, 0);
        root.add(spot);
      }
      cards.float(floating);
      arrange();
    },
  };
}
