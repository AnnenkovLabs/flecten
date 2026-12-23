import { openExternal } from "../desktop";
import { fileViewer } from "../file-viewer.svelte";

let inApp: ((href: string) => boolean) | undefined;

/** Lets the app show some addresses itself, such as the project's own pull requests. */
export function showLinksInApp(show: (href: string) => boolean): void {
  inApp = show;
}

/** Opens a web address: in the app when it has a place for it, else in the browser. */
export function openLink(href: string, browser = false): void {
  if (!browser && inApp?.(href)) return;
  void openExternal(href).catch(() => undefined);
}

/** Opens what a tag in a prompt stands for. A picture belongs to its message, not to this. */
export function openTag(target: Element, browser = false): boolean {
  const link = target.closest("a.link-tag")?.getAttribute("href");
  if (link) {
    openLink(link, browser);
    return true;
  }
  const { kind, path } = target.closest<HTMLElement>(".prompt-mention")?.dataset ?? {};
  if (!path || (kind !== "file" && kind !== "pull-request")) return false;
  if (kind === "file") void fileViewer.open(path);
  else openLink(path, browser);
  return true;
}
