import { randomUUID } from "node:crypto";
import { existsSync } from "node:fs";
import { mkdir, readdir, rename, rm } from "node:fs/promises";
import { join } from "node:path";
import { z } from "zod";
import { installedBrowser } from "./installed";
import { extractZip, readZipIndex } from "./zip";

/** Gets the two browsers: what the machine has, what was fetched before, else a download. */

export interface InstallProgress {
  name: string;
  received: number;
  total: number;
}

export interface InstallOptions {
  dir: string;
  signal: AbortSignal;
  onProgress(progress: InstallProgress): void;
}

const CAMOUFOX_VERSION = "159.0-beta.52";
/** Size of each release zip and SHA-256 of its central directory. */
const CAMOUFOX_BUILDS: Record<string, { target: string; size: number; sha256: string }> = {
  "linux-x64": {
    target: "lin.x86_64",
    size: 1_736_927_675,
    sha256: "cbe8d517d66157fb2d93df37552062ef329496cfd02408e187716378ee0a8eed",
  },
  "linux-arm64": {
    target: "lin.arm64",
    size: 1_729_406_654,
    sha256: "95d252fcc92429f53ca72628686c081847b6b19cc18783738a35d501db73d55d",
  },
  "darwin-x64": {
    target: "mac.x86_64",
    size: 1_735_150_668,
    sha256: "be5c2058e8ebcb888ea708596cd6bb0712195c24f094261bddf2fb2aeb457fc1",
  },
  "darwin-arm64": {
    target: "mac.arm64",
    size: 1_727_104_639,
    sha256: "d2bb5c4101d124304e4205597dd7536f2b9f1af6dd9b1c7237b0bd1f3f3343b7",
  },
  "win32-x64": {
    target: "win.x86_64",
    size: 1_751_915_848,
    sha256: "179d1cb1ef315bb954dda86a8c00299600d140d094924cc20f8f4d4f12299536",
  },
};

const MAC_RESOURCES = "Camoucat.app/Contents/Resources";

function camoufoxLayout(platform: NodeJS.Platform) {
  if (platform === "darwin")
    return { binary: "Camoucat.app/Contents/MacOS/camoucat", fonts: `${MAC_RESOURCES}/fonts` };
  return { binary: platform === "win32" ? "camoucat.exe" : "camoucat-bin", fonts: "fonts" };
}

/** Unpacks into a staging folder first, so a broken download leaves no half browser behind. */
async function staged(target: string, fill: (staging: string) => Promise<void>): Promise<void> {
  const staging = `${target}.part-${randomUUID().slice(0, 8)}`;
  try {
    await mkdir(staging, { recursive: true });
    await fill(staging);
    await rm(target, { recursive: true, force: true });
    await rename(staging, target);
  } finally {
    await rm(staging, { recursive: true, force: true });
  }
}

export async function camoufoxBinary(options: InstallOptions): Promise<string> {
  const override = process.env.FLECTEN_CAMOUFOX_PATH?.trim();
  if (override) return override;
  const layout = camoufoxLayout(process.platform);
  const root = join(options.dir, "camoufox", CAMOUFOX_VERSION);
  const binary = join(root, layout.binary);
  if (existsSync(binary)) return binary;
  // There is no Windows arm64 build; the x86_64 one runs there.
  const arch = process.platform === "win32" ? "x64" : process.arch;
  const build = CAMOUFOX_BUILDS[`${process.platform}-${arch}`];
  if (!build) throw new Error(`Camoufox has no build for ${process.platform} ${process.arch}.`);
  const url = `https://github.com/daijro/camoufox/releases/download/v${CAMOUFOX_VERSION}/camoucat-${CAMOUFOX_VERSION}-${build.target}.zip`;
  const index = await readZipIndex(url, options.signal);
  if (index.size !== build.size || index.sha256 !== build.sha256)
    throw new Error("The Camoufox release does not match the pinned build.");
  await staged(root, async (staging) => {
    await extractZip(index, staging, {
      // The bundled fonts are most of the archive; without them it looks like this computer.
      wanted: (entry) => !entry.name.startsWith(`${layout.fonts}/`),
      signal: options.signal,
      onProgress: (received, total) => options.onProgress({ name: "Camoufox", received, total }),
    });
    await mkdir(join(staging, layout.fonts), { recursive: true });
  });
  return binary;
}

const ChromeVersionsSchema = z.object({
  channels: z.object({
    Stable: z.object({
      // It names a folder, so only digits and dots.
      version: z
        .string()
        .max(40)
        .refine((version) => version.split(".").every((part) => part && Number(part) >= 0)),
      downloads: z.object({
        chrome: z.array(z.object({ platform: z.string(), url: z.url() })),
      }),
    }),
  }),
});

const VERSIONS_URL =
  "https://googlechromelabs.github.io/chrome-for-testing/last-known-good-versions-with-downloads.json";

function chromeBuild(platform: NodeJS.Platform, arch: string) {
  if (platform === "darwin") {
    const name = arch === "arm64" ? "mac-arm64" : "mac-x64";
    const app = "Google Chrome for Testing.app/Contents/MacOS/Google Chrome for Testing";
    return { name, binary: `chrome-${name}/${app}` };
  }
  if (platform === "win32") return { name: "win64", binary: "chrome-win64/chrome.exe" };
  if (arch === "x64") return { name: "linux64", binary: "chrome-linux64/chrome" };
  return undefined;
}

export async function chromeBinary(options: InstallOptions): Promise<string> {
  const found = installedBrowser();
  if (found) return found;
  const build = chromeBuild(process.platform, process.arch);
  if (!build)
    throw new Error("No Chrome or Chromium found. Install Chromium with the system packages.");
  const root = join(options.dir, "chrome");
  for (const version of await readdir(root).catch(() => [])) {
    const binary = join(root, version, build.binary);
    if (!version.includes(".part-") && existsSync(binary)) return binary;
  }
  const response = await fetch(VERSIONS_URL, {
    signal: AbortSignal.any([options.signal, AbortSignal.timeout(30_000)]),
  });
  if (!response.ok) throw new Error(`Chrome versions: HTTP ${response.status}`);
  const stable = ChromeVersionsSchema.parse(await response.json()).channels.Stable;
  const url = stable.downloads.chrome.find((entry) => entry.platform === build.name)?.url;
  if (!url) throw new Error(`Chrome for Testing has no ${build.name} build.`);
  const index = await readZipIndex(url, options.signal);
  await staged(join(root, stable.version), (staging) =>
    extractZip(index, staging, {
      signal: options.signal,
      onProgress: (received, total) => options.onProgress({ name: "Chrome", received, total }),
    }),
  );
  return join(root, stable.version, build.binary);
}
