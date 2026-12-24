import type { VrAgent } from "../client/types";
import { t } from "../text";
import type { createCaption } from "./caption";
import type { Cards } from "./cards";
import { createGate, squats } from "./gate";
import type { Keyboard } from "./keyboard";
import type { Slip } from "./slip";
import type { Situation } from "./status";

interface Delivery {
  agent: VrAgent;
  now: Situation;
  cards: Cards;
  slip: Slip;
  keyboard: Keyboard;
  caption: ReturnType<typeof createCaption>;
  playing(): boolean;
  /** Ten squats; resolves when the round is over. */
  squat(): Promise<unknown>;
  refresh(): void;
}

/** One sentence from the person, spoken or typed, goes where it was meant for. */
export function createDelivery(parts: Delivery) {
  const { agent, now, cards, slip, keyboard, caption, refresh } = parts;
  const gate = createGate(parts.squat, send);

  function send(text: string, voiced: boolean): void {
    void agent
      .send(text, voiced)
      .catch(() => caption.show(t("Could not connect to your computer.")));
    refresh();
  }

  function deliver(text: string, voiced: boolean): void {
    if (now.connection === "unpaired") {
      void agent
        .pair(text)
        .then((ok) => (ok ? keyboard.close() : caption.show(t("That code did not work."))));
      return;
    }
    const fixed = slip.picking ? slip.replace(text) : undefined;
    const card = cards.current;
    if (fixed === undefined && card?.kind === "question") {
      slip.show(text);
      void agent.answer(card.id, { text }).catch(() => {});
      return;
    }
    if (fixed !== undefined && gate.held !== undefined) {
      gate.replace(fixed);
      return;
    }
    if (fixed === undefined) slip.show(text);
    const wait =
      gate.held !== undefined ||
      (fixed === undefined && now.phase === "idle" && !parts.playing() && squats.get());
    if (!wait) {
      send(fixed ?? text, voiced);
      return;
    }
    gate.add(text, voiced);
    slip.show(gate.held ?? text);
    refresh();
  }

  return {
    deliver,
    /** A request waits for the squats to end. */
    get holding(): boolean {
      return gate.held !== undefined;
    },
  };
}
