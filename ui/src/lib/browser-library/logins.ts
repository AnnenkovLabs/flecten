import type {
  BrowserProfile,
  LoginDraft,
  LoginItem,
  LoginUse,
} from "../../../../shared/browser-library";
import { t } from "../i18n.svelte";

export const needsAttention = (login: LoginItem): boolean => login.weak || login.reused;

export function filterLogins(
  logins: readonly LoginItem[],
  find: string,
  attentionOnly: boolean,
): LoginItem[] {
  const wanted = find.trim().toLowerCase();
  return logins.filter(
    (login) =>
      (!attentionOnly || needsAttention(login)) &&
      [login.title, login.username, ...login.sites].some((text) =>
        text.toLowerCase().includes(wanted),
      ),
  );
}

export function monogram(login: LoginItem): string {
  const [first = "?"] = (login.title || login.sites[0] || login.username).trim();
  return first.toUpperCase();
}

/** A one-time code is read and typed in two halves. */
export function codeGroups(code: string): [string, string] {
  const half = Math.ceil(code.length / 2);
  return [code.slice(0, half), code.slice(half)];
}

export const secondsLeft = (until: number, now: number): number =>
  Math.max(0, Math.ceil((until - now) / 1000));

/** A login as the form starts with it; absent secrets keep what is stored. */
export function draftOf(login: LoginItem | undefined): LoginDraft {
  return {
    ...(login ? { id: login.id } : {}),
    title: login?.title ?? "",
    sites: login?.sites ?? [],
    username: login?.username ?? "",
    use: login?.use ?? "ask",
    // Absent means every profile, so a change of anything else must carry it along.
    ...(login?.profile ? { profile: login.profile } : {}),
  };
}

export const linesOf = (text: string): string[] =>
  text
    .split("\n")
    .map((line) => line.trim())
    .filter(Boolean);

/** Called while drawing, so the words follow the interface language. */
export const usesOf = (): { value: LoginUse; label: string }[] => [
  { value: "ask", label: t("Ask me") },
  { value: "always", label: t("Always on this site") },
  { value: "never", label: t("Never") },
];

/** The main profile has no name of its own. */
export const profileName = (profile: BrowserProfile): string => profile.name || t("Main");

export const profileChoices = (
  profiles: readonly BrowserProfile[],
): { value: string; label: string }[] => [
  { value: "", label: t("Every profile") },
  ...profiles.map((profile) => ({ value: profile.id, label: profileName(profile) })),
];
