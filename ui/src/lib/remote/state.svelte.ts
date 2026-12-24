import type { RemoteSession } from "../../../../shared/remote";

export const browser =
  typeof window !== "undefined" &&
  !window.desktop &&
  (window.location?.protocol === "http:" || window.location?.protocol === "https:");

export const remote = $state({
  session: null as RemoteSession | null,
  workspace: "",
  phase: "reconnecting" as "live" | "reconnecting" | "offline",
  lastSeen: Date.now(),
  disconnected: false,
});

export function protocolUrl(
  scheme: "flecten-media" | "flecten-summary" | "flecten-app",
  rest: string,
) {
  return browser
    ? `/api/workspaces/${encodeURIComponent(remote.workspace)}/protocol/${scheme}/${rest}`
    : `${scheme}://${rest}`;
}

export function groupedCode(code: string) {
  return [code.slice(0, 4), code.slice(4, 8), code.slice(8, 12)].filter(Boolean).join(" ");
}

export function deviceLabel() {
  const data = (navigator as Navigator & { userAgentData?: { platform: string } }).userAgentData;
  const platform = data?.platform || navigator.platform;
  if (platform === "iPad" || (platform === "MacIntel" && navigator.maxTouchPoints > 1))
    return "iPad";
  if (platform === "iPhone" || platform === "iOS") return "iPhone";
  if (platform === "Android" || navigator.userAgent.includes("Android")) return "Android phone";
  if (platform === "macOS" || platform === "MacIntel") return "Mac";
  if (platform === "Windows" || platform === "Win32") return "Windows PC";
  if (platform === "Linux" || navigator.userAgent.includes("Linux")) return "Linux PC";
  return "Browser";
}
