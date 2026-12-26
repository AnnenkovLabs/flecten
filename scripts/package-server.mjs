// Packs the headless server: the agent, its JavaScript helper, the web UI and the installer, for one Linux architecture.
import { cp, mkdir, mkdtemp, rm, stat } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { checkGlibc } from "./glibc";

const root = resolve(import.meta.dir, "..");
const { version } = await Bun.file(join(root, "package.json")).json();
const arch = process.env.FLECTEN_TARGET_ARCH?.trim() || process.arch;
if (arch !== "x64" && arch !== "arm64") throw new Error(`Unsupported server architecture: ${arch}`);
const release = join(root, "release");
const tarball = join(release, `flecten-server-${version}-linux-${arch}.tar.gz`);

const stage = await mkdtemp(join(tmpdir(), "flecten-server-"));
try {
  await mkdir(join(stage, "install"));
  for (const name of ["flecten-agent", "flecten-js"]) {
    checkGlibc(join(root, "dist", name));
    await cp(join(root, "dist", name), join(stage, name));
  }
  for (const [from, to] of [
    ["LICENSE", "LICENSE"],
    ["dist/THIRD_PARTY_NOTICES.md", "THIRD_PARTY_NOTICES.md"],
  ])
    await cp(join(root, from), join(stage, "licenses", to));
  await cp(join(root, "ui/dist"), join(stage, "ui/dist"), { recursive: true });
  // Flecten's own source for the lines: the desktop's `source/` resources, listed once.
  const builder = Bun.YAML.parse(await Bun.file(join(root, "electron-builder.yml")).text());
  for (const { from, to, filter } of builder.extraResources) {
    if (!to.startsWith("source/")) continue;
    if (!filter) {
      await cp(join(root, from), join(stage, to));
      continue;
    }
    const match = (pattern, path) => new Bun.Glob(pattern).match(path);
    for await (const path of new Bun.Glob("**/*").scan(join(root, from)))
      if (
        filter.some((p) => !p.startsWith("!") && match(p, path)) &&
        !filter.some((p) => p.startsWith("!") && match(p.slice(1), path))
      )
        await cp(join(root, from, path), join(stage, to, path));
  }
  await cp(join(root, "install/server.sh"), join(stage, "install/server.sh"));
  await mkdir(release, { recursive: true });
  const tar = Bun.spawnSync(["tar", "-czf", tarball, "-C", stage, "."], {
    stdout: "inherit",
    stderr: "inherit",
  });
  if (!tar.success) throw new Error("tar failed");
  // The installer is also a release asset of its own: the one-line install downloads it.
  if (arch === "x64") await cp(join(root, "install/server.sh"), join(release, "server.sh"));
  console.log(`wrote ${tarball} (${(await stat(tarball)).size} bytes)`);
} finally {
  await rm(stage, { recursive: true, force: true });
}
