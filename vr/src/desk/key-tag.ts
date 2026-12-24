import { Group } from "three";
import type { Touch } from "../contracts";
import { createButton } from "../surface";
import { t } from "../text";
import { contactShadow } from "./materials";
import { rest } from "./place";
import { tap } from "./sound";

/** The way to type without speaking: a small wool tag at the near edge. */
export function createKeyTag(touch: Touch, press: () => void): Group {
  const key = createButton({
    label: t("Keyboard"),
    width: 124,
    height: 32,
    touch,
    tap: () => tap("wood", 0.5),
    onPress: press,
  });
  rest(key.object, 32, 1.1);
  const tag = new Group();
  tag.add(contactShadow(0.12, 0.022, 0.35), key.object);
  return tag;
}
