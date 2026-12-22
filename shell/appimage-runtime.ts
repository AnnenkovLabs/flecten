import { existsSync } from "node:fs";
import { chmod, copyFile, cp, mkdir, readlink, rename, rm, symlink, writeFile } from "node:fs/promises";
import { dirname, join } from "node:path";

export async function copyAppImageRuntime(
  profile: string,
  agent: string,
  uiDir: string | undefined,
  version: string,
  parent: AbortSignal,
) {
  const signal = AbortSignal.any([parent, AbortSignal.timeout(60_000)]);
  const runtime = join(profile, "runtime");
  const binary = join(runtime, "flecten-agent");
  const ui = join(runtime, "ui");
  const source = uiDir || join(dirname(agent), "app.asar.unpacked", "ui", "dist");
  signal.throwIfAborted();
  await mkdir(runtime, { recursive: true, mode: 0o700 });
  await copyFile(agent, `${binary}.tmp`);
  await chmod(`${binary}.tmp`, 0o755);
  // The source a line reads goes with the agent; `flectenSource` looks for it beside the binary.
  const tree = join(dirname(agent), "source");
  await rm(join(runtime, "source"), { recursive: true, force: true });
  if (existsSync(tree)) await cp(tree, join(runtime, "source"), { recursive: true });
  await rm(`${ui}.tmp`, { recursive: true, force: true });
  await cp(source, `${ui}.tmp`, {
    recursive: true,
    filter: () => {
      signal.throwIfAborted();
      return true;
    },
  });
  signal.throwIfAborted();

  // Linux cannot rename over a populated directory. Publish the staged tree via one link swap.
  const previous = await readlink(ui).catch((error) => {
    if (error.code !== "ENOENT") throw error;
  });
  const next = previous === "ui.a" ? "ui.b" : "ui.a";
  await rm(join(runtime, next), { recursive: true, force: true });
  await rename(`${ui}.tmp`, join(runtime, next));
  await symlink(next, `${ui}.tmp`);
  await rename(`${ui}.tmp`, ui);
  await rename(`${binary}.tmp`, binary);
  await writeFile(join(runtime, "version.tmp"), version, { signal });
  await rename(join(runtime, "version.tmp"), join(runtime, "version"));
  if (previous === "ui.a" || previous === "ui.b")
    await rm(join(runtime, previous), { recursive: true, force: true });
}
