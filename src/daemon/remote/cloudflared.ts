import { execFile } from "node:child_process";
import { existsSync } from "node:fs";
import { chmod, mkdir, mkdtemp, readdir, rename, rm } from "node:fs/promises";
import { join } from "node:path";
import { promisify } from "node:util";

export const CLOUDFLARED_VERSION = "2026.12.2";

type Pins = Readonly<Record<string, { asset: string; sha256: string; archive?: true }>>;

export const CLOUDFLARED_PINS: Pins = {
  "linux-x64": {
    asset: "cloudflared-linux-amd64",
    sha256: "758796d8fdea3c095a6899865e50a7a80b99d12d63a6e0e881ac14dcb1da51c2",
  },
  "linux-arm64": {
    asset: "cloudflared-linux-arm64",
    sha256: "4dcab96c353485a9b7f3919c2762f2875560553469460c821a696b6f16e2d947",
  },
  "linux-arm": {
    asset: "cloudflared-linux-arm",
    sha256: "e175a36a85d351d0eb2078bd1f7b7b1ce65330644ab85ce30849244f4eb60010",
  },
  "darwin-x64": {
    asset: "cloudflared-darwin-amd64.tgz",
    sha256: "f64432dc7b116f78f70853900cc2bb2fd8bc2d9b38acd704b23dcdce2cacfa97",
    archive: true,
  },
  "darwin-arm64": {
    asset: "cloudflared-darwin-arm64.tgz",
    sha256: "9a01239dc2fbdb1af4b7ea7230db612069ae2e6a2ca4466ee70e18b04b7156e3",
    archive: true,
  },
  "win32-x64": {
    asset: "cloudflared-windows-amd64.exe",
    sha256: "6957105acaf646bd45a85f651057bde93738a7124dc41d6324f8abfe530a7264",
  },
};

const run = promisify(execFile);

export async function resolveCloudflared(
  profileDir: string,
  signal: AbortSignal,
  base = "https://github.com/cloudflare/cloudflared/releases/download",
  pins: Pins = CLOUDFLARED_PINS,
): Promise<string | null> {
  const installed = Bun.which("cloudflared");
  if (installed) return installed;

  const dir = join(profileDir, "remote", "bin");
  const name = `cloudflared-${CLOUDFLARED_VERSION}${process.platform === "win32" ? ".exe" : ""}`;
  const path = join(dir, name);
  if (existsSync(path)) return path;

  const pin = pins[`${process.platform}-${process.arch}`];
  if (!pin) return null;
  const timeout = AbortSignal.any([signal, AbortSignal.timeout(120_000)]);
  await mkdir(dir, { recursive: true });
  const staging = await mkdtemp(join(dir, ".download-"));
  try {
    const response = await fetch(`${base}/${CLOUDFLARED_VERSION}/${pin.asset}`, {
      signal: timeout,
    });
    if (!response.ok) throw new Error(`cloudflared download failed (${response.status})`);
    const bytes = await response.arrayBuffer();
    const download = join(staging, pin.asset);
    await Bun.write(download, bytes);
    if (new Bun.CryptoHasher("sha256").update(bytes).digest("hex") !== pin.sha256)
      throw new Error("cloudflared SHA-256 mismatch");

    const binary = pin.archive ? join(staging, "cloudflared") : download;
    if (pin.archive)
      await run("tar", ["-xzf", download, "-C", staging, "cloudflared"], { signal: timeout });
    await chmod(binary, 0o755);
    timeout.throwIfAborted();
    await rename(binary, path);
    for (const entry of await readdir(dir, { withFileTypes: true })) {
      if (entry.isFile() && entry.name !== name && entry.name.startsWith("cloudflared-"))
        await rm(join(dir, entry.name), { force: true });
    }
    return path;
  } finally {
    await rm(staging, { recursive: true, force: true });
  }
}
