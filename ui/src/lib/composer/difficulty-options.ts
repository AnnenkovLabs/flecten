import { DIFFICULTIES, DIFFICULTY_NAMES, type Difficulty } from "../../../../shared/difficulty";
import { t } from "../i18n.svelte";
import type { IconName } from "../icons";

const ICONS: Record<Difficulty, IconName> = {
  standard: "gauge",
  cardinal: "compass",
  flash: "flash",
  "ux-overthink": "wand",
  "crash-test": "hammer",
  persistent: "hourglass",
};

/** Names stay the same in every language, descriptions follow the interface language. */
export function difficultyOptions() {
  const descriptions: Record<Difficulty, string> = {
    standard: t("The usual way of working"),
    cardinal: t("Digs down to the real cause and fixes it there"),
    flash: t("Shortest path to a correct result, no extra steps"),
    "ux-overthink": t("Adds its own small touches that make the result feel polished"),
    "crash-test": t("Builds it, then tries hard to break it and fixes what fails"),
    persistent: t("Keeps going while the result can still get noticeably better"),
  };
  return DIFFICULTIES.map((value) => ({
    value,
    label: DIFFICULTY_NAMES[value],
    description: descriptions[value],
    icon: ICONS[value],
  }));
}
