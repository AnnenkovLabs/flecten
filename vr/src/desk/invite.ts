import { Group } from "three";
import type { RoundResult, Touch } from "../contracts";
import { createArrival, createButton } from "../surface";
import { type MessageKey, t } from "../text";
import { contactShadow } from "./materials";
import { createOffer } from "./offer";
import { face, rest } from "./place";
import { tap } from "./sound";

const LABELS: Record<RoundResult["kind"], MessageKey> = {
  blades: "Play: cut cubes",
  toss: "Play: cut fruit",
  squats: "Play: ten squats",
};

/** While the agent works, a wool button by the person's right hand starts a round. */
export function createInvite(
  touch: Touch,
  play: (kind: RoundResult["kind"]) => void,
  say: (text: string) => void,
) {
  const object = new Group();
  const lift = new Group();
  const button = createButton({
    label: "",
    tone: "amber",
    width: 176,
    height: 38,
    touch,
    tap: () => tap("wood", 0.5),
    onPress: () => play(offer.kind),
  });
  rest(button.object, 38, 0.9);
  lift.add(contactShadow(0.17, 0.026, 0.35), button.object);
  object.add(lift);
  face(object, 0.27, 0, 0.37);
  const arrival = createArrival(lift);
  const offer = createOffer(
    (on) => {
      if (!on) return arrival.hide();
      button.setLabel(t(LABELS[offer.kind]));
      arrival.show();
    },
    () => say(t("I have started. If you want to play meanwhile, press the button on the right.")),
  );
  return {
    object,
    played: () => offer.played(),
    update(dt: number, working: boolean, free: boolean): void {
      offer.update(dt, working, free);
      arrival.update(dt);
    },
  };
}
