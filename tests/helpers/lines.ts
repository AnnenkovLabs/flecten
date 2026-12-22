import { mkdir, mkdtemp, realpath, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { type AppService, createAppService } from "../../src/app/service";
import { type Daemon, startDaemon } from "../../src/daemon/daemon";
import type { ModelEvent } from "../../src/providers/types";
import { FAKE_RUNTIME } from "./daemon";
import { scriptedProvider } from "./fake-provider";

export const tool = (name: string, args: unknown): ModelEvent[] => [
  { type: "tool_call", name, id: crypto.randomUUID(), args },
  { type: "done", reason: "tool_use" },
];
export const reply = () => tool("say", { text: "Received", done: true });
/** Runs `run` against the Lines workspace of a throwaway profile, with its own daemon. */
export async function fixture(
  scripts: ModelEvent[][],
  run: (
    app: AppService,
    project: string,
    model: ReturnType<typeof scriptedProvider>,
  ) => Promise<void>,
) {
  const profile = await realpath(await mkdtemp(join(tmpdir(), "lines-")));
  const home = join(profile, "lines");
  const project = join(profile, "project");
  const before = {
    FLECTEN_PROFILE: process.env.FLECTEN_PROFILE,
    FLECTEN_CONFIG: process.env.FLECTEN_CONFIG,
    FLECTEN_LINES: process.env.FLECTEN_LINES,
  };
  let app: AppService | undefined;
  let daemon: Daemon | undefined;
  try {
    process.env.FLECTEN_PROFILE = profile;
    process.env.FLECTEN_LINES = "1";
    delete process.env.FLECTEN_CONFIG;
    await mkdir(home);
    await mkdir(project);
    const config = join(profile, "project-config.json");
    await Bun.write(config, JSON.stringify({ lines: { enabled: false } }));
    daemon = await startDaemon({
      profile,
      runtime: FAKE_RUNTIME,
      env: { PATH: process.env.PATH, HOME: profile, FLECTEN_CONFIG: config },
    });
    const model = scriptedProvider(scripts);
    app = await createAppService(home, null, undefined, model);
    await run(app, project, model);
  } finally {
    await app?.dispose();
    await daemon?.stop();
    for (const [key, value] of Object.entries(before)) {
      if (value === undefined) delete process.env[key];
      else process.env[key] = value;
    }
    await rm(profile, { recursive: true, force: true });
  }
}
export const person = { device: "desktop", input: "text" } as const;
