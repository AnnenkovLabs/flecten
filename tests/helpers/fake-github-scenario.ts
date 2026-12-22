import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { ModelEvent } from "../../src/providers/types";
import { waitFor } from "./daemon";
import { fakeGitHub, project, start, withEnvironment } from "./fake-github";

/**
 * A profile with one project, a fake GitHub and a Lines runtime that is connected to it as the App.
 * `prepare` runs before the runtime starts, for remotes and fixtures that must exist first.
 */
export async function scenario(
  scripts: ModelEvent[][],
  run: (c: Awaited<ReturnType<typeof open>>) => Promise<void>,
  prepare: (profile: string, path: string) => Promise<void> = async () => undefined,
  server?: { url: string },
) {
  const profile = await mkdtemp(join(tmpdir(), "flecten-github-"));
  const github = fakeGitHub();
  let stop = async () => {};
  try {
    await withEnvironment(profile, github.url, async () => {
      const path = await project(profile);
      await prepare(profile, path);
      const opened = await open(profile, path, github, scripts, server);
      stop = async () => {
        await opened.app.dispose();
        await opened.daemon.stop();
      };
      await run(opened);
    });
  } finally {
    await stop();
    github.stop();
    await rm(profile, { recursive: true, force: true, maxRetries: 10, retryDelay: 100 });
  }
}

async function open(
  profile: string,
  path: string,
  github: ReturnType<typeof fakeGitHub>,
  scripts: ModelEvent[][],
  server?: { url: string },
) {
  const started = await start(profile, scripts, server);
  const runtime = started.app.lines;
  if (!runtime) throw new Error("Missing Lines workspace");
  const line = runtime.first;
  await runtime.update(line.book.line.id, { github: true });
  const gh = runtime.github;
  const { url } = await gh.app.connect();
  const state = new URL(url).searchParams.get("state");
  await fetch(`${new URL(url).origin}/github/created?code=abc&state=${state}`, {
    redirect: "manual",
  });
  await gh.app.refresh();
  await gh.login("alice");
  await gh.poller.cycle(); // baseline: nothing before now is history to answer
  const turn = async (key: string) => {
    await waitFor(
      () => line.book.journal.some((e) => e.dedupeKey === key && e.decision !== "woke"),
      20_000,
    );
    return line.book.journal.findLast((e) => e.dedupeKey === key);
  };
  return { ...started, github, path, profile, runtime, line, gh, turn };
}
