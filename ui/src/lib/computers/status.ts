import type { Computer, ComputerActivity, ComputerStatus } from "../../../../shared/computers";
import { i18n, t } from "../i18n.svelte";

export function statusWord(status: ComputerStatus): string {
  if (status === "online") return t("Online");
  if (status === "connecting") return t("Connecting");
  if (status === "offline") return t("Offline");
  return status === "refused" ? t("Removed this computer") : t("Needs a Flecten update");
}

/** Chats that stopped for a decision of the person. */
export function waitingChats(activity: readonly ComputerActivity[]): number {
  return activity.filter((item) => item.approvals + item.questions > 0).length;
}

export function needsDecision(count: number): string {
  return count === 1 ? t("1 needs your decision") : t("{0} need your decision", [count]);
}

const UNITS = [
  ["day", 86_400],
  ["hour", 3600],
  ["minute", 60],
] as const;

function ago(iso: string, now: Date): string {
  const seconds = Math.max(0, (now.getTime() - Date.parse(iso)) / 1000);
  const format = new Intl.RelativeTimeFormat(i18n.locale, { numeric: "auto", style: "short" });
  for (const [unit, size] of UNITS)
    if (seconds >= size) return format.format(-Math.floor(seconds / size), unit);
  return format.format(0, "second");
}

/** The second line of a computer in the sidebar menu. */
export function computerStatus(
  computer: Pick<Computer, "status" | "lastSeenAt">,
  activity: readonly ComputerActivity[],
  now = new Date(),
): string {
  if (computer.status === "online") {
    const waiting = waitingChats(activity);
    if (waiting) return needsDecision(waiting);
    const working = activity.filter((item) => item.running).length;
    return working ? t("Online, {0} working", [working]) : t("Online");
  }
  if (computer.status === "offline" && computer.lastSeenAt)
    return t("Offline, seen {0}", [ago(computer.lastSeenAt, now)]);
  return statusWord(computer.status);
}

/** Why the folders of a computer that is out of reach are dimmed. */
export function awayTooltip(
  computer: Pick<Computer, "name" | "status" | "lastSeenAt">,
  now = new Date(),
): string {
  if (computer.status !== "offline") return `${computer.name}\n${statusWord(computer.status)}`;
  return computer.lastSeenAt
    ? t("{0} is offline, seen {1}", [computer.name, ago(computer.lastSeenAt, now)])
    : t("{0} is offline", [computer.name]);
}

/** How the sidebar marks a folder or a chat of another computer. */
export interface PlaceMark {
  /** The computer's name, unless the list already shows that computer only. */
  tag: string | undefined;
  tooltip: string;
  away: boolean;
}

export function placeMark(
  computer: Pick<Computer, "name" | "status" | "lastSeenAt">,
  activity: readonly ComputerActivity[],
  tagged: boolean,
  now = new Date(),
): PlaceMark {
  const away = computer.status !== "online";
  const tooltip = away
    ? awayTooltip(computer, now)
    : `${computer.name}\n${computerStatus(computer, activity, now)}`;
  return { tag: tagged ? computer.name : undefined, tooltip, away };
}
