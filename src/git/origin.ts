import { run } from "./exec";

export function parseOrigin(value: string): { host: string; repo: string } | null {
  const text = value.trimEnd();
  let host: string;
  let path: string;
  if (text.startsWith("https://") || text.startsWith("ssh://")) {
    const url = URL.parse(text);
    if (!url) return null;
    host = url.hostname;
    path = url.pathname.slice(1);
  } else {
    const address = text.slice(text.lastIndexOf("@") + 1);
    const colon = address.indexOf(":");
    if (colon < 1) return null;
    host = address.slice(0, colon);
    if (host.includes("/") || host.includes("\\")) return null;
    path = address.slice(colon + 1);
    if (path.startsWith("/")) path = path.slice(1);
  }
  if (path.endsWith(".git")) path = path.slice(0, -4);
  const parts = path.split("/");
  return host && parts.length === 2 && parts.every(Boolean) ? { host, repo: path } : null;
}

const known = new Map<string, Promise<string | null>>();

/** Host and repository of `origin`, the same on every computer that has a clone. */
// shortcut: remembered until restart; watch the Git config if people change `origin` on the fly.
export function repositoryOf(cwd: string): Promise<string | null> {
  const found = known.get(cwd) ?? readRepository(cwd);
  known.set(cwd, found);
  return found;
}

async function readRepository(cwd: string): Promise<string | null> {
  try {
    const result = await run("git", cwd, ["config", "--get", "remote.origin.url"], {
      timeoutMs: 3000,
    });
    const origin = result.ok ? parseOrigin(result.stdout) : null;
    return origin ? `${origin.host}/${origin.repo}`.toLowerCase() : null;
  } catch {
    return null;
  }
}
