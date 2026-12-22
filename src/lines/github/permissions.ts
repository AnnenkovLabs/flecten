import type { LinesGitHubState } from "../../../shared/lines";
import { GitHubError } from "./api";
import type { GitHub } from "./github";

/** What the App asks for. Each one is used by an operation of the `github` tool or by the poller. */
export const PERMISSIONS: Record<string, "read" | "write"> = {
  metadata: "read",
  contents: "write",
  pull_requests: "write",
  issues: "write",
  checks: "write",
  actions: "write",
  workflows: "write",
  vulnerability_alerts: "write",
  security_events: "write",
  secret_scanning_alerts: "write",
};
type Granted = Record<string, string>;

const has = (granted: Granted, name: string, level: string) =>
  granted[name] === level || granted[name] === "write" || granted[name] === "admin";

export const lacking = (granted: Granted) =>
  Object.entries(PERMISSIONS)
    .filter(([name, level]) => !has(granted, name, level))
    .map(([name, level]) => ({ name, level }));

/**
 * Where the person has to click so that the App gets what it lacks. An App that exists already is
 * first edited by its owner; then each installation accepts the change.
 */
export function needs(gh: GitHub): LinesGitHubState["needs"] {
  const { app, installations } = gh.app.store.data;
  if (!app?.permissions) return [];
  const mine = lacking(app.permissions);
  const edit = mine.length
    ? [
        {
          step: "app" as const,
          url: `https://github.com/settings/apps/${app.slug}/permissions`,
          permissions: mine,
        },
      ]
    : [];
  return [
    ...edit,
    ...installations.flatMap((item) => {
      if (!item.permissions || !item.url) return [];
      // Only what the App already asks for can be accepted on the installation's page.
      const waiting = lacking(item.permissions).filter((p) =>
        has(app.permissions ?? {}, p.name, p.level),
      );
      return waiting.length
        ? [{ step: "accept" as const, url: item.url, account: item.account, permissions: waiting }]
        : [];
    }),
  ];
}

/**
 * A 403 in words the line can act on. GitHub names the permissions an endpoint takes in
 * `x-accepted-github-permissions`: sets split by `;`, members of one set by `,`.
 */
export function explain(gh: GitHub, repo: string, error: unknown): Error {
  if (!(error instanceof GitHubError) || error.status !== 403)
    return error instanceof Error ? error : new Error(String(error));
  const granted = gh.app.store.data.installations.find((i) =>
    i.repositories.some((r) => r.fullName === repo),
  )?.permissions;
  const sets = (error.accepted ?? "").split(";").flatMap((set) => {
    const members = set.split(",").flatMap((item) => {
      const [name, level] = item.trim().split("=");
      return name && level ? [{ name, level }] : [];
    });
    return members.length ? [members] : [];
  });
  const gaps = sets.map((set) => set.filter((p) => !has(granted ?? {}, p.name, p.level)));
  const [first] = gaps;
  if (!granted || !first || gaps.some((gap) => !gap.length)) return error;
  // The settings page reads the App again the next time it opens.
  gh.app.store.data.refreshedAt = 0;
  return new Error(
    `Flecten's GitHub App does not have the permission ${first.map((p) => `${p.name} (${p.level})`).join(", ")} for ${repo} yet. The person grants it in Lines settings, under GitHub. Tell them.`,
  );
}
