import type { LinesPresence, LinesRhythm } from "../../../../shared/lines";
import { t } from "../i18n.svelte";
import { dayGroup, days, time } from "./labels";
export function rhythmGroups(rhythm: LinesRhythm) {
  const groups = new Map<string, number[]>();
  for (const id of days) {
    const day = rhythm.days.find((d) => d.day === id);
    if (!day) continue;
    const text =
      day.restFrom && day.restTo && day.spreadMinutes <= 90
        ? t("usually resting {0} to {1}", [day.restFrom, day.restTo])
        : t("irregular");
    const list = groups.get(text) ?? [];
    list.push(id);
    groups.set(text, list);
  }
  return Array.from(groups, ([text, list]) => t("{0}: {1}", [dayGroup(list), text]));
}
export function presenceLabel(presence: LinesPresence) {
  if (presence.state === "active") return t("Active");
  if (presence.state === "around") return t("Around");
  if (!presence.lastActiveAt) return t("Away");
  const since = time(presence.lastActiveAt);
  return presence.expectedBackAt
    ? t("Away since {0}, usually back around {1}", [since, time(presence.expectedBackAt)])
    : t("Away since {0}", [since]);
}
