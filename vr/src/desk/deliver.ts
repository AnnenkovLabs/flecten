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
  /** The sentence did not go: give it back to the person, and say why. */
  lost(text: string, why: string): void;
}

/** One sentence from the person, spoken or typed, goes where it was meant for. */
export function createDelivery(parts: Delivery) {
  const { agent, now, cards, slip, keyboard, caption, refresh } = parts;
  const gate = createGate(parts.squat, send);

  function send(text: string, voiced: boolean): void {
    void agent.send(text, voiced).catch(() => {
      // Nothing to correct: it never got there.
      slip.hide();
      parts.lost(text, t("Could not connect to your computer."));
    });
    refresh();
  }

  function deliver(text: string, voiced: boolean): void {
    if (now.connection === "unpaired") {
      void agent
        .pair(text)
        .then((ok) => (ok ? keyboard.close() : caption.show(t("That code did not work."))));
      return;
    }
    const fix = slip.picking ? slip.replace(text) : undefined;
    const card = cards.current;
    if (!fix && card?.kind === "question") {
      slip.show(text);
      void agent
        .answer(card.id, { text })
        .catch(() => caption.show(t("Could not connect to your computer.")));
      return;
    }
    if (fix && gate.held !== undefined) {
      gate.replace(fix.text);
      return;
    }
    if (fix) {
      // The first sentence has gone already: say what was wrong in it, not the whole request again.
      send(t('I said "{was}" by mistake, I meant "{now}".', fix), voiced);
      return;
    }
    slip.show(text);
    const wait =
      gate.held !== undefined || (now.phase === "idle" && !parts.playing() && squats.get());
    if (!wait) {
      send(text, voiced);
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
