import { BlockList, isIP } from "node:net";
import type { ComputerRoute } from "../../shared/computers";
import { loopback, peerAddress, privateNetworks } from "./pairing";
import type { SavedComputer } from "./store";

/** Best first. */
const KINDS = ["local", "lan", "tailscale", "ssh", "internet"] as const;
export type RouteKind = (typeof KINDS)[number];
export const rank = (kind: RouteKind) => KINDS.indexOf(kind);

const tailnet = new BlockList();
tailnet.addSubnet("100.64.0.0", 10);
tailnet.addSubnet("fd7a:115c:a1e0::", 48, "ipv6");

export function kindOf(url: string): RouteKind {
  const { name } = peerAddress(url);
  const family = isIP(name) === 6 ? "ipv6" : "ipv4";
  if (name === "localhost" || (isIP(name) && loopback.check(name, family))) return "local";
  if (name.endsWith(".ts.net") || (isIP(name) && tailnet.check(name, family))) return "tailscale";
  const near = isIP(name)
    ? privateNetworks.check(name, family)
    : name.endsWith(".local") || !name.includes(".");
  return near ? "lan" : "internet";
}

/** One way this computer may try. */
export interface Way {
  route: SavedComputer["route"];
  kind: RouteKind;
  /** The other computer told it, so it has to prove who it is before it gets the secret. */
  learned: boolean;
}

export const wayKey = ({ route }: Way) => (route.kind === "ssh" ? "ssh" : route.url);

/** The addresses another computer told that are worth keeping: origins a secret may travel to. */
export function toldAddresses(addresses: readonly string[]) {
  return addresses.flatMap((address) => {
    try {
      return [peerAddress(address).origin];
    } catch {
      return [];
    }
  });
}

/**
 * The person's route and the learned ones, best first. A secret that was paired over https or
 * SSH never travels over plain http.
 */
export function ways(saved: SavedComputer, kind = kindOf): Way[] {
  const { route } = saved;
  const plain = route.kind === "link" && route.url.startsWith("http:");
  const learned = [...new Set(saved.addresses ?? [])].filter(
    (url) => (plain || url.startsWith("https:")) && !(route.kind === "link" && route.url === url),
  );
  return [
    { route, kind: route.kind === "ssh" ? ("ssh" as const) : kind(route.url), learned: false },
    ...learned.map((url) => ({
      route: { kind: "link" as const, url },
      kind: kind(url),
      learned: true,
    })),
  ].sort((a, b) => rank(a.kind) - rank(b.kind));
}

export function describeWay(way: Way, active: string | undefined): ComputerRoute {
  const { route, kind, learned } = way;
  const link = route.kind === "link" ? peerAddress(route.url) : undefined;
  return {
    kind,
    address: route.kind === "ssh" ? route.host : (link?.host ?? ""),
    secure: link?.secure ?? true,
    active: wayKey(way) === active,
    learned,
  };
}
