import type { LinkMark } from "./marks";
import type { Address, LinkTag } from "./tag";

/** The label, or null when the page says nothing more than its own address does. */
type Reader = (address: Address) => string | null;

function joined(...parts: (string | null | undefined)[]): string {
  return parts.filter(Boolean).join(" · ");
}

/** `my-page_title` as words. */
function words(slug: string | undefined): string | null {
  if (!slug) return null;
  const text = slug.replaceAll("-", " ").replaceAll("_", " ").replaceAll("+", " ").trim();
  return text ? text.charAt(0).toUpperCase() + text.slice(1) : null;
}

/** The segment after a known one: `after(path, "issue")` of `/acme/issue/ENG-12`. */
function after(path: readonly string[], ...names: string[]): string | undefined {
  const at = path.findIndex((segment) => names.includes(segment));
  return at < 0 ? undefined : path[at + 1];
}

/** A page named by its last segment, with the service in front when the logo does not say it. */
const page =
  (name: string, shown = true): Reader =>
  ({ path }) =>
    joined(shown ? name : null, words(path.at(-1))) || name;

const named =
  (name: string): Reader =>
  () =>
    name;

/** Notion ends a slug with the id of the page. */
function notion({ path }: Address): string {
  const parts = (path.at(-1) ?? "").split("-");
  if ((parts.at(-1)?.length ?? 0) === 32) parts.pop();
  return words(parts.join("-")) ?? "Notion";
}

function youtube({ url, path }: Address): string {
  const [first, second] = path;
  const start = url.searchParams.get("t") ?? url.searchParams.get("start");
  const seconds = Number.parseInt(start ?? "", 10);
  const time =
    seconds > 0 ? `${Math.floor(seconds / 60)}:${String(seconds % 60).padStart(2, "0")}` : null;
  if (first?.startsWith("@")) return first;
  if (first === "playlist") return "YouTube · playlist";
  if (first === "results") return joined("YouTube", url.searchParams.get("search_query"));
  if (first === "shorts") return "YouTube Shorts";
  if (first === "channel" || first === "c") return joined("YouTube", second);
  return joined("YouTube", time);
}

function google({ url, path }: Address): string {
  return path[0] === "search" ? (url.searchParams.get("q") ?? "Google") : joined("Google", path[0]);
}

function googleDocs({ path }: Address): LinkTag {
  switch (path[0]) {
    case "spreadsheets":
      return { mark: "google-sheet", label: "Google Sheets" };
    case "presentation":
      return { mark: "google-drive", label: "Google Slides" };
    case "forms":
      return { mark: "google-doc", label: "Google Forms" };
    default:
      return { mark: "google-doc", label: "Google Docs" };
  }
}

function npm({ path }: Address): string {
  if (path[0] !== "package") return joined("npm", path[0]);
  const scoped = path[1]?.startsWith("@");
  const name = scoped ? path.slice(1, 3).join("/") : path[1];
  const version = after(path.slice(scoped ? 3 : 2), "v");
  return version ? `${name}@${version}` : (name ?? "npm");
}

function reddit({ path }: Address): string {
  const [kind, name, section, , slug] = path;
  const place =
    (kind === "r" || kind === "u" || kind === "user") && name
      ? `${kind === "r" ? "r" : "u"}/${name}`
      : null;
  return joined(place, section === "comments" ? words(slug) : null) || "Reddit";
}

function post(name: string): Reader {
  return ({ path }) => {
    const user = path[0];
    if (!user) return name;
    const handle = user.startsWith("@") ? user : `@${user}`;
    return path[1] === "status" || path[1] === "post" ? joined(handle, "post") : handle;
  };
}

function telegram({ path }: Address): string {
  const [first, second] = path;
  if (!first) return "Telegram";
  if (first === "s" && second) return `@${second}`;
  return first === "c" || first.startsWith("+") || first === "joinchat" ? "Telegram" : `@${first}`;
}

function stackOverflow({ path }: Address): string {
  if (path[0] === "questions") return words(path[2]) ?? joined("Stack Overflow", path[1]);
  return "Stack Overflow";
}

function huggingFace({ path }: Address): string {
  const kinds = new Set(["datasets", "spaces", "papers", "docs", "collections", "blog"]);
  const own = kinds.has(path[0] ?? "") ? path.slice(1) : path;
  return own.slice(0, 2).join("/") || "Hugging Face";
}

function arxiv({ path }: Address): string {
  const id = after(path, "abs", "pdf", "html") ?? "";
  return joined("arXiv", id.endsWith(".pdf") ? id.slice(0, -4) : id);
}

function figma({ path }: Address): string {
  return words(path[0] === "community" ? path[3] : path[2]) ?? "Figma";
}

function docker({ path }: Address): string {
  if (path[0] === "_") return path[1] ?? "Docker Hub";
  return path[0] === "r" ? path.slice(1, 3).join("/") : "Docker Hub";
}

function atlassian({ url, path }: Address): LinkTag {
  const issue = after(path, "browse") ?? url.searchParams.get("selectedIssue");
  if (issue) return { mark: "ticket", label: issue };
  if (path[0] === "wiki")
    return {
      mark: "book",
      label: joined("Confluence", after(path, "pages") ? words(path.at(-1)) : null),
    };
  return { mark: "ticket", label: joined("Jira", after(path, "projects")) };
}

function sentry({ path }: Address): string {
  return joined("Sentry", after(path, "issues"));
}

const SERVICES: Readonly<Record<string, readonly [LinkMark, Reader]>> = {
  // Work
  "linear.app": [
    "linear",
    ({ path }) => after(path, "issue") ?? joined("Linear", words(path.at(-1))),
  ],
  "trello.com": ["trello", ({ path }) => words(path[2]) ?? "Trello"],
  "app.asana.com": ["ticket", named("Asana")],
  "app.clickup.com": ["ticket", ({ path }) => joined("ClickUp", after(path, "t"))],
  "notion.so": ["notion", notion],
  "notion.com": ["notion", notion],
  "app.notion.com": ["notion", notion],
  "figma.com": ["figma", figma],
  "miro.com": ["board", named("Miro")],
  "excalidraw.com": ["board", named("Excalidraw")],
  "framer.com": ["framer", page("Framer", false)],
  "loom.com": ["loom", named("Loom")],
  "drive.google.com": ["google-drive", named("Google Drive")],
  "calendar.google.com": ["calendar", named("Google Calendar")],
  "meet.google.com": ["video", ({ path }) => joined("Google Meet", path[0])],
  "zoom.us": ["zoom", named("Zoom")],
  "maps.google.com": ["maps", named("Google Maps")],
  "maps.app.goo.gl": ["maps", named("Google Maps")],
  "google.com": ["google", google],
  "dropbox.com": ["dropbox", named("Dropbox")],
  "slack.com": ["slack", named("Slack")],
  "app.slack.com": ["slack", named("Slack")],
  "teams.microsoft.com": ["teams", named("Teams")],
  "discord.com": ["discord", named("Discord")],
  "discord.gg": ["discord", ({ path }) => joined("Discord", path[0])],
  "t.me": ["telegram", telegram],
  // Code
  "npmjs.com": ["npm", npm],
  "jsr.io": ["package", ({ path }) => path.slice(0, 2).join("/") || "JSR"],
  "pypi.org": ["python", ({ path }) => after(path, "project") ?? "PyPI"],
  "docs.python.org": ["python", page("Python", false)],
  "crates.io": ["package", ({ path }) => joined("crates.io", after(path, "crates"))],
  "docs.rs": ["package", ({ path }) => joined("docs.rs", path[0])],
  "pkg.go.dev": ["package", ({ path }) => joined("Go", path.slice(-2).join("/"))],
  "rubygems.org": ["package", ({ path }) => joined("RubyGems", after(path, "gems"))],
  "packagist.org": [
    "package",
    ({ path }) => joined("Packagist", after(path, "packages") && path.slice(1, 3).join("/")),
  ],
  "aur.archlinux.org": ["package", ({ path }) => joined("AUR", after(path, "packages"))],
  "archlinux.org": [
    "package",
    ({ path }) => (path[0] === "packages" ? joined("Arch", path.at(-1)) : "Arch Linux"),
  ],
  "flathub.org": ["package", ({ path }) => joined("Flathub", path.at(-1))],
  "hub.docker.com": ["container", docker],
  "ghcr.io": ["container", ({ path }) => path.join("/") || "ghcr.io"],
  "developer.mozilla.org": ["book", page("MDN")],
  "stackoverflow.com": ["question", stackOverflow],
  "superuser.com": ["question", ({ path }) => words(path[2]) ?? "Super User"],
  "codepen.io": ["codepen", ({ path }) => joined("CodePen", path[0])],
  "codesandbox.io": ["container", named("CodeSandbox")],
  "stackblitz.com": ["container", ({ path }) => joined("StackBlitz", path.at(-1))],
  "vercel.com": ["vercel", ({ path }) => path.slice(0, 2).join("/") || "Vercel"],
  "sentry.io": ["bug", sentry],
  "marketplace.visualstudio.com": [
    "package",
    ({ url }) => url.searchParams.get("itemName") ?? "VS Code Marketplace",
  ],
  // Models
  "huggingface.co": ["huggingface", huggingFace],
  "claude.ai": ["claude", ({ path }) => joined("Claude", path[0])],
  "platform.claude.com": ["claude", page("Claude", false)],
  "code.claude.com": ["claude", page("Claude Code", false)],
  "docs.anthropic.com": ["claude", page("Anthropic", false)],
  "anthropic.com": ["claude", page("Anthropic", false)],
  "chatgpt.com": ["openai", named("ChatGPT")],
  "openai.com": ["openai", page("OpenAI", false)],
  "platform.openai.com": ["openai", page("OpenAI", false)],
  "developers.openai.com": ["openai", page("OpenAI", false)],
  "gemini.google.com": ["gemini", named("Gemini")],
  "ai.google.dev": ["gemini", page("Gemini", false)],
  "aistudio.google.com": ["gemini", named("AI Studio")],
  // Reading
  "arxiv.org": ["paper", arxiv],
  "doi.org": ["paper", ({ path }) => joined("DOI", path.join("/"))],
  "medium.com": ["medium", ({ path }) => path[0] ?? "Medium"],
  "dev.to": ["book", ({ path }) => joined("DEV", words(path[1]) ?? path[0])],
  "habr.com": ["book", ({ path }) => joined("Habr", after(path, "articles", "post", "news"))],
  "news.ycombinator.com": ["news", ({ url }) => joined("Hacker News", url.searchParams.get("id"))],
  "reddit.com": ["reddit", reddit],
  "old.reddit.com": ["reddit", reddit],
  // People
  "x.com": ["x", post("X")],
  "twitter.com": ["x", post("X")],
  "bsky.app": ["bluesky", ({ path }) => (path[1] ? joined(`@${path[1]}`, path[2]) : "Bluesky")],
  "threads.com": ["threads", ({ path }) => path[0] ?? "Threads"],
  "threads.net": ["threads", ({ path }) => path[0] ?? "Threads"],
  "mastodon.social": ["mastodon", ({ path }) => path[0] ?? "Mastodon"],
  "linkedin.com": ["linkedin", ({ path }) => words(after(path, "in", "company")) ?? "LinkedIn"],
  "instagram.com": [
    "instagram",
    ({ path }) => (path[0] === "p" || path[0] === "reel" || !path[0] ? "Instagram" : `@${path[0]}`),
  ],
  "tiktok.com": ["tiktok", ({ path }) => path[0] ?? "TikTok"],
  "dribbble.com": [
    "dribbble",
    ({ path }) =>
      path[0] === "shots"
        ? (words(path[1]?.split("-").slice(1).join("-")) ?? "Dribbble")
        : (path[0] ?? "Dribbble"),
  ],
  "behance.net": ["behance", ({ path }) => words(path[2]) ?? path[0] ?? "Behance"],
  "pinterest.com": ["pinterest", named("Pinterest")],
  // Listening and watching
  "youtube.com": ["youtube", youtube],
  "m.youtube.com": ["youtube", youtube],
  "music.youtube.com": ["youtube", named("YouTube Music")],
  "youtu.be": ["youtube", ({ url }) => youtube({ url, host: "", path: [] })],
  "vimeo.com": ["vimeo", ({ path }) => joined("Vimeo", path[0])],
  "twitch.tv": ["twitch", ({ path }) => path[0] ?? "Twitch"],
  "open.spotify.com": ["spotify", ({ path }) => joined("Spotify", path[0])],
};

/** Services where every customer has a host of their own. */
const FAMILIES: readonly (readonly [string, LinkMark, Reader])[] = [
  [".slack.com", "slack", ({ host }) => joined("Slack", host.slice(0, -".slack.com".length))],
  [".sentry.io", "bug", sentry],
  [".notion.site", "notion", notion],
  [".zoom.us", "zoom", named("Zoom")],
  [".wikipedia.org", "wikipedia", ({ path }) => words(after(path, "wiki")) ?? "Wikipedia"],
  [".stackexchange.com", "question", ({ path }) => words(path[2]) ?? "Stack Exchange"],
];

export function serviceTag(address: Address): LinkTag | null {
  const { host } = address;
  if (host === "docs.google.com") return googleDocs(address);
  if (host.endsWith(".atlassian.net")) return atlassian(address);
  const family = FAMILIES.find(([suffix]) => host.endsWith(suffix));
  const known = Object.hasOwn(SERVICES, host) ? SERVICES[host] : undefined;
  const [mark, reader] = known ?? (family ? [family[1], family[2]] : []);
  const label = reader?.(address);
  return mark && label ? { mark, label } : null;
}
