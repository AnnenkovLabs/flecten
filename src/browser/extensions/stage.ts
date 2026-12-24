import { randomUUID } from "node:crypto";
import { cp } from "node:fs/promises";
import { join } from "node:path";
import type { BrowserMode } from "../../../shared/browser";
import type { ExtensionBuild, ExtensionOffer } from "../../../shared/browser-library";
import { adapt, adaptable } from "./adapt";
import { describeExtension, type Manifest, readManifest } from "./manifest";
import { type openPairs, searchAddons } from "./pairs";
import type { BuildRecord } from "./records";
import { type Fetch, parseSource } from "./sources";
import { unpack } from "./unpack";

/** Downloads and prepares the packages of one extension, without installing anything. */

export const BROWSER: Record<BrowserMode, string> = { devtools: "Chrome", browse: "Firefox" };

/** A build that did not work out, and why. */
export interface FailedBuild {
  mode: BrowserMode;
  reason: string;
}
export const failure = ({ mode, reason }: FailedBuild) => `${BROWSER[mode]}: ${reason}`;
export const otherMode = (mode: BrowserMode): BrowserMode =>
  mode === "devtools" ? "browse" : "devtools";

export interface Staged {
  /** The unpacked copy waiting to be moved into place; `build.path` is empty until then. */
  folder: string;
  build: BuildRecord;
  name: string;
  description: string;
  icon?: string;
  manifest: Manifest;
}

export interface Staging {
  dir: string;
  signal: AbortSignal;
  get: Fetch;
}

const fresh = (staging: Staging) => join(staging.dir, randomUUID().slice(0, 8));

async function staged(
  folder: string,
  origin: Pick<BuildRecord, "key" | "mode" | "source" | "from" | "match">,
): Promise<Staged> {
  const manifest = await readManifest(folder);
  const { name, description, icon, ...details } = await describeExtension(folder, manifest);
  return {
    folder,
    manifest,
    name,
    description,
    ...(icon ? { icon } : {}),
    build: { ...details, ...origin, path: "", stamp: randomUUID() },
  };
}

export async function stageSource(
  from: string,
  match: ExtensionBuild["match"],
  staging: Staging,
): Promise<Staged> {
  const folder = fresh(staging);
  const unpacked = await unpack(parseSource(from), folder, staging.signal, staging.get);
  const { id: key, ...origin } = unpacked;
  return staged(folder, { ...origin, key, match });
}

export async function stageAdapted(
  origin: { folder: string; build: BuildRecord },
  staging: Staging,
): Promise<Staged> {
  const to = otherMode(origin.build.mode);
  if (!adaptable(await readManifest(origin.folder), to))
    throw new Error(`This package needs something ${BROWSER[to]} does not have.`);
  const folder = fresh(staging);
  await cp(origin.folder, folder, { recursive: true });
  await adapt(folder, to, origin.build.key);
  const { key, source, from } = origin.build;
  return staged(folder, { key, source, from, mode: to, match: "adapted" });
}

/** The other browser's package from an address, which has to be one that browser runs. */
export async function stageOther(
  address: string,
  mode: BrowserMode,
  staging: Staging,
): Promise<Staged> {
  const other = await stageSource(address, "store", staging);
  if (other.build.mode === mode) return other;
  throw new Error(`${address} is not a ${BROWSER[mode]} extension.`);
}

export interface Choice {
  /** For which browsers; both unless chosen. */
  modes?: BrowserMode[] | undefined;
  /** An address of the other browser's package, or `adapt`. */
  other?: string | undefined;
}

export async function gather(
  from: string,
  { modes = ["devtools", "browse"], other }: Choice,
  staging: Staging,
  pairs: ReturnType<typeof openPairs>,
) {
  const primary = await stageSource(from, "original", staging);
  const missing = otherMode(primary.build.mode);
  const failed: FailedBuild[] = [];
  let second: Staged | undefined;
  let candidates: ExtensionOffer["candidates"] = [];
  if (modes.includes(missing)) {
    try {
      if (other === "adapt") second = await stageAdapted(primary, staging);
      else {
        const address = other ?? (await pairs.address(primary.build, staging.signal));
        if (address) second = await stageOther(address, missing, staging);
      }
    } catch (error) {
      staging.signal.throwIfAborted();
      failed.push({ mode: missing, reason: (error as Error).message });
    }
    if (!second) {
      // Only Mozilla's store can be searched.
      if (primary.build.source === "chrome-web-store")
        candidates = await searchAddons(primary.name, staging.signal, staging.get).catch(() => []);
      if (!failed.length)
        failed.push({ mode: missing, reason: "there is no certain version for it." });
    }
  }
  const builds = [primary, second].filter(
    (item): item is Staged => item !== undefined && modes.includes(item.build.mode),
  );
  const movable = adaptable(primary.manifest, missing);
  // Only the other browser was asked for, so the choices have to travel with the refusal.
  if (!builds.length)
    throw new Error(
      [
        ...failed.map(failure),
        ...candidates.map((found) => `Similar: ${found.name}, ${found.from}.`),
        movable ? 'Or give "adapt" as the other build.' : "",
      ]
        .filter(Boolean)
        .join(" "),
    );
  return { primary, builds, candidates, failed, adaptable: movable };
}
