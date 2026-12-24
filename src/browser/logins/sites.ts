import { isIP } from "node:net";
import type { LoginSite } from "../../../shared/browser";

/** The host of a cookie domain or password entry, without the leading dot and `www.`. */
export function hostOf(domain: string): string {
  let host = domain.toLowerCase();
  if (host.startsWith(".")) host = host.slice(1);
  return host.startsWith("www.") ? host.slice(4) : host;
}

export function hostOfUrl(url: string): string | undefined {
  try {
    const parsed = new URL(url);
    if (parsed.protocol !== "http:" && parsed.protocol !== "https:") return undefined;
    return hostOf(parsed.hostname) || undefined;
  } catch {
    return undefined;
  }
}

export function under(host: string, site: string): boolean {
  return host === site || host.endsWith(`.${site}`);
}

export function underAny(host: string, sites: Iterable<string>): string | undefined {
  for (const site of sites) if (under(host, site)) return site;
  return undefined;
}

/** A host whose parent domain is itself among the hosts is counted under that parent. */
export function foldSites(
  cookieHosts: readonly string[],
  passwordHosts: readonly string[],
  otherHosts: readonly string[] = [],
): LoginSite[] {
  const known = new Set([...cookieHosts, ...passwordHosts, ...otherHosts]);
  const root = (host: string): string => {
    if (isIP(host)) return host;
    const labels = host.split(".");
    for (let index = labels.length - 1; index > 0; index -= 1) {
      const parent = labels.slice(index).join(".");
      if (known.has(parent)) return parent;
    }
    return host;
  };
  const found = new Map<string, LoginSite>();
  const entry = (host: string): LoginSite => {
    const site = root(host);
    const existing = found.get(site);
    if (existing) return existing;
    const created = { site, cookies: 0, passwords: 0 };
    found.set(site, created);
    return created;
  };
  for (const host of cookieHosts) entry(host).cookies += 1;
  for (const host of passwordHosts) entry(host).passwords += 1;
  for (const host of otherHosts) entry(host);
  return [...found.values()].sort((a, b) => a.site.localeCompare(b.site));
}
