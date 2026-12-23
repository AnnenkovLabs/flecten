import { t } from "../i18n.svelte";
import type { LinkMark } from "./marks";
import type { Address, LinkTag } from "./tag";

const SHA = 7;

function isNumber(value: string | undefined): value is string {
  return (
    value !== undefined && value !== "" && [...value].every((char) => char >= "0" && char <= "9")
  );
}

function joined(...parts: (string | null | undefined)[]): string {
  return parts.filter(Boolean).join(" · ");
}

/** `#L10-L20`, `#L10C3-L20C1` and GitLab's `#L10-20` as `:10-20`. */
function lines(hash: string): string {
  if (!hash.startsWith("#L")) return "";
  const numbers = hash
    .slice(1)
    .split("-")
    .map((part) => Number.parseInt(part.startsWith("L") ? part.slice(1) : part, 10))
    .filter((line) => line > 0);
  return numbers.length ? `:${numbers.slice(0, 2).join("-")}` : "";
}

function file(path: readonly string[], hash: string): string | null {
  const name = path.at(-1);
  return name ? `${name}${lines(hash)}` : null;
}

/** What a pull request or issue link points at inside its page. */
function spot(hash: string): string | null {
  if (hash.startsWith("#pullrequestreview-")) return t("review");
  if (
    hash.startsWith("#issuecomment-") ||
    hash.startsWith("#discussion") ||
    hash.startsWith("#note_")
  )
    return t("comment");
  return null;
}

/** Pages of a GitHub repository that are named by their address alone. */
const REPO_PAGES: Readonly<Record<string, () => string>> = {
  pulls: () => "PR",
  issues: () => t("issues"),
  discussions: () => t("discussions"),
  actions: () => "Actions",
  releases: () => t("releases"),
  tags: () => t("tags"),
  branches: () => t("branches"),
  commits: () => t("commits"),
  wiki: () => "Wiki",
  security: () => t("security"),
  projects: () => t("projects"),
  milestones: () => t("milestones"),
  labels: () => t("labels"),
  packages: () => t("packages"),
  settings: () => t("settings"),
};

const PULL_PAGES: Readonly<Record<string, () => string>> = {
  files: () => t("changes"),
  changes: () => t("changes"),
  commits: () => t("commits"),
  checks: () => t("checks"),
};

function githubRepo([owner, repo, kind, ...rest]: string[], url: URL): string {
  const name = `${owner}/${repo}`;
  const [first, second, third] = rest;
  switch (kind) {
    case undefined:
      return name;
    case "pull":
      if (!isNumber(first)) break;
      if (second === "commits" && third) return joined(`PR #${first}`, third.slice(0, SHA));
      return joined(`PR #${first}`, spot(url.hash) ?? PULL_PAGES[second ?? ""]?.());
    case "issues":
      if (isNumber(first)) return joined(t("Issue #{0}", [first]), spot(url.hash));
      break;
    case "discussions":
      if (isNumber(first)) return joined(t("Discussion #{0}", [first]), spot(url.hash));
      break;
    case "commit":
      if (first) return first.slice(0, SHA);
      break;
    case "commits":
      if (first) return joined(rest.join("/"), t("commits"));
      break;
    case "compare":
      if (first) return rest.join("/");
      break;
    case "blob":
    case "blame":
    case "raw":
    case "edit":
      return file(rest.slice(1), url.hash) ?? name;
    case "tree":
      return joined(repo, rest.join("/"));
    case "actions":
      if (first === "runs" && second)
        return third === "job" && rest[3] ? t("Job {0}", [rest[3]]) : t("Run {0}", [second]);
      if (first === "workflows" && second) return second;
      break;
    case "releases":
      if (first === "tag" && second) return joined(repo, second);
      if (first === "download" && rest.length > 2) return rest.at(-1) ?? name;
      if (first === "latest") return joined(repo, t("latest release"));
      break;
    case "milestone":
      if (first) return joined(repo, t("Milestone {0}", [first]));
      break;
    case "projects":
      if (first) return joined(repo, t("Project {0}", [first]));
      break;
    case "labels":
      if (first) return joined(repo, first);
      break;
    case "wiki":
      if (first) return joined("Wiki", first.replaceAll("-", " "));
      break;
    case "security":
      if (first === "advisories" && second) return second;
      break;
  }
  return joined(name, REPO_PAGES[kind]?.() ?? [kind, ...rest].join("/"));
}

/** First segments of github.com that are pages of GitHub itself, not owners. */
const GITHUB_PAGES = new Set([
  "about",
  "apps",
  "codespaces",
  "collections",
  "contact",
  "customer-stories",
  "enterprise",
  "events",
  "explore",
  "features",
  "issues",
  "login",
  "logout",
  "marketplace",
  "new",
  "notifications",
  "pricing",
  "pulls",
  "search",
  "security",
  "sessions",
  "settings",
  "signup",
  "site",
  "stars",
  "topics",
  "trending",
]);

function github({ url, path }: Address): string {
  const [first, second, ...rest] = path;
  if (!first) return "GitHub";
  if (first === "orgs" || first === "users" || first === "sponsors") {
    const [kind, number] = rest;
    if (kind === undefined && second) return second;
    if (kind === "projects" && number) return joined(second, t("Project {0}", [number]));
    if (kind === "discussions" && number) return joined(second, t("Discussion #{0}", [number]));
    return joined(second, rest.join("/"));
  }
  if (first === "advisories" && second) return second;
  if (GITHUB_PAGES.has(first)) return joined("GitHub", url.searchParams.get("q") ?? path.join("/"));
  return second ? githubRepo(path, url) : first;
}

/** GitLab puts everything that is not the repository's own path after a `-` segment. */
function gitlab({ url, path }: Address): string {
  if (!path.length) return "GitLab";
  const split = path.indexOf("-");
  if (split < 0) return path.join("/");
  const repo = path[split - 1] ?? "";
  const [kind, first, ...rest] = path.slice(split + 1);
  if (!first) return joined(repo, kind);
  switch (kind) {
    case "merge_requests":
      return isNumber(first) ? joined(`MR !${first}`, spot(url.hash)) : joined(repo, "MR");
    case "issues":
    case "work_items":
      return isNumber(first)
        ? joined(t("Issue #{0}", [first]), spot(url.hash))
        : joined(repo, t("issues"));
    case "commit":
      return first.slice(0, SHA);
    case "blob":
    case "blame":
    case "raw":
      return file(rest, url.hash) ?? repo;
    case "tree":
      return joined(repo, [first, ...rest].join("/"));
    case "compare":
      return [first, ...rest].join("/");
    case "pipelines":
      return t("Pipeline {0}", [first]);
    case "jobs":
      return t("Job {0}", [first]);
    case "milestones":
      return joined(repo, t("Milestone {0}", [first]));
    default:
      return joined(repo, first);
  }
}

function bitbucket({ url, path }: Address): string {
  const [owner, repo, kind, first, ...rest] = path;
  if (!owner) return "Bitbucket";
  if (!repo) return owner;
  if (kind === "pull-requests" && isNumber(first)) return joined(`PR #${first}`, spot(url.hash));
  if (kind === "issues" && isNumber(first)) return t("Issue #{0}", [first]);
  if (kind === "commits" && first) return first.slice(0, SHA);
  if (kind === "src" && rest.length) return rest.at(-1) ?? repo;
  return `${owner}/${repo}`;
}

/** Forgejo and Gitea keep GitHub's address shapes, with their own words for a few of them. */
function forgejo({ url, path }: Address): string {
  const [owner, repo, kind, first, ...rest] = path;
  if (!owner) return "Codeberg";
  if (!repo) return owner;
  if (kind === "pulls" && isNumber(first)) return joined(`PR #${first}`, spot(url.hash));
  if (kind === "src" && rest.length > 1) return file(rest.slice(1), url.hash) ?? repo;
  return githubRepo(path, url);
}

type Reader = (address: Address) => string;
const HOSTS: Readonly<Record<string, readonly [LinkMark, Reader]>> = {
  "github.com": ["github", github],
  "gist.github.com": ["github", ({ path }) => joined("Gist", path[0])],
  "raw.githubusercontent.com": [
    "github",
    ({ path, url }) => file(path.slice(3), url.hash) ?? path.slice(0, 2).join("/"),
  ],
  "docs.github.com": ["github", ({ path }) => joined("Docs", path.at(-1)?.replaceAll("-", " "))],
  "gitlab.com": ["gitlab", gitlab],
  "gitlab.gnome.org": ["gitlab", gitlab],
  "gitlab.freedesktop.org": ["gitlab", gitlab],
  "gitlab.archlinux.org": ["gitlab", gitlab],
  "invent.kde.org": ["gitlab", gitlab],
  "salsa.debian.org": ["gitlab", gitlab],
  "bitbucket.org": ["git", bitbucket],
  "codeberg.org": ["git", forgejo],
};

export function gitTag(address: Address): LinkTag | null {
  const known = Object.hasOwn(HOSTS, address.host) ? HOSTS[address.host] : undefined;
  return known ? { mark: known[0], label: known[1](address) } : null;
}
