import { z } from "zod";
import { productEnv } from "../../shared/environment.cjs";
import { MoveIdSchema, MoveManifestSchema, MoveMarkSchema } from "../../shared/moves";
import { assertNothingRuns } from "../app/sandbox-move";
import type { Handler } from "../app/server-session-handlers";
import type { AppService } from "../app/service";
import { loadConfig } from "../config/load";
import { serialized } from "../sandbox/git";
import { SandboxManager } from "../sandbox/manager";
import { SANDBOX_WAIT_MS } from "../sandbox/setup";
import { assertSessionId } from "../store/events/index";
import { scanSession } from "../store/events/session-scan";
import { MoveError } from "./error";
import { movesDir } from "./folder";
import { findRepo, head } from "./folder-state";
import { mustGit } from "./git";
import { type LandHost, landedMove, landPackage } from "./land";
import { lookAt } from "./look";
import { type Mark, readMark, writeMark } from "./mark";
import { buildPackage, knownCommits } from "./pack";
import { settleMove } from "./settle";

export const MOVE_COMMANDS = [
  "chat.move.commits",
  "chat.move.known",
  "chat.move.land",
  "chat.move.landed",
  "chat.move.look",
  "chat.move.pack",
  "chat.move.settle",
] as const;
export type MoveCommandType = (typeof MOVE_COMMANDS)[number];

const MAX_COMMITS = 4000;
const LONG_MS = 10 * 60_000;
const Commit = MoveManifestSchema.shape.git.unwrap().shape.tip;
const Session = z.object({ sessionId: z.string().min(1) });
const Known = z.object({ commits: z.array(Commit).max(MAX_COMMITS) });
const Pack = Session.extend({
  moveId: MoveIdSchema,
  known: z.array(Commit).max(200),
  to: MoveMarkSchema.shape.peer.pick({ location: true, name: true }),
  include: z.array(z.string().min(1)).max(200).default([]),
});
const Land = z.object({ manifest: MoveManifestSchema });
const Landed = z.object({ moveId: MoveIdSchema, close: z.boolean().optional() });
const Settle = Session.extend({
  moveId: MoveIdSchema,
  outcome: z.enum(["left", "stayed"]),
  to: MoveMarkSchema.shape.peer.optional(),
});

function profile(): string {
  const directory = productEnv("PROFILE")?.trim();
  if (!directory) throw new MoveError("failed", "This runtime has no profile folder.");
  return directory;
}

function assertIdle(app: AppService, sessionId: string): void {
  const busy = () => new MoveError("busy", "Finish or stop the work of this chat first.");
  const activity = app.session.activity().find((entry) => entry.sessionId === sessionId);
  if (app.session.busy(sessionId) || activity?.approvals || activity?.state?.questions?.length)
    throw busy();
  try {
    assertNothingRuns(app, sessionId);
  } catch {
    throw busy();
  }
}

/** The runtime side of moving a chat; see `shared/moves.ts`. */
export function moveHandlers(app: AppService): Record<MoveCommandType, Handler> {
  const cwd = () => app.info().cwd;
  const sandboxes = async () => {
    const info = app.info();
    const config = await loadConfig(info.cwd, productEnv("CONFIG"));
    return new SandboxManager({
      project: info.cwd,
      root: config.sandboxes?.root,
      trusted: () => info.trustAccepted,
    });
  };
  const workFolder = async (sessionId: string) =>
    (await (await sandboxes()).forSession(sessionId))?.path ?? cwd();
  const summary = async (sessionId: string) => {
    assertSessionId(sessionId);
    const found = await scanSession(cwd(), sessionId);
    if (!found) throw new MoveError("failed", "There is no such chat in this folder.");
    return found;
  };
  const release = async (sessionId: string) => {
    assertIdle(app, sessionId);
    await app.session.flush(sessionId);
    await app.session.close(sessionId);
    await app.flushSessionIndex();
  };
  /**
   * Packing and settling of one chat take turns: a settle that overtook a packing still under way
   * would be written over by it, and the chat would stay `leaving`.
   */
  const inTurn = <T>(sessionId: string, task: () => Promise<T>) =>
    serialized(`chat-move:${cwd()}:${sessionId}`, task);
  const host = (): LandHost => ({
    cwd: cwd(),
    profile: profile(),
    sandboxes,
    deleteSession: (id) => app.deleteSession(id, { confirm: true }),
  });

  return {
    "chat.move.look": async (command) => {
      const { sessionId } = Session.parse(command);
      const { title } = await summary(sessionId);
      const mark = await readMark(cwd(), sessionId);
      const problems: Parameters<typeof lookAt>[0]["problems"] = [];
      if (app.lines || (mark && mark.state !== "arrived")) problems.push("fixed");
      try {
        assertIdle(app, sessionId);
      } catch {
        problems.push("busy");
      }
      const folder = await workFolder(sessionId);
      return { look: await lookAt({ cwd: cwd(), folder, sessionId, title, problems }) };
    },
    "chat.move.commits": async (command) => {
      const { sessionId } = Session.parse(command);
      await summary(sessionId);
      const repo = await findRepo(await workFolder(sessionId), AbortSignal.timeout(60_000));
      if (!repo || !(await head(repo))) return { commits: [] };
      const listed = await mustGit(repo.git, ["rev-list", `--max-count=${MAX_COMMITS}`, "HEAD"]);
      return { commits: listed.split("\n").filter(Boolean) };
    },
    "chat.move.known": async (command) => {
      const { commits } = Known.parse(command);
      const repo = await findRepo(cwd(), AbortSignal.timeout(60_000));
      return { known: repo ? await knownCommits(repo, commits) : [] };
    },
    "chat.move.pack": async (command) => {
      const { sessionId, moveId, known, to, include } = Pack.parse(command);
      return inTurn(sessionId, async () => {
        const { title } = await summary(sessionId);
        const mark = await readMark(cwd(), sessionId);
        const again = mark?.state === "leaving" && mark.id === moveId;
        if (app.lines || (mark && mark.state !== "arrived" && !again))
          throw new MoveError("fixed", "This chat cannot move.");
        const { previous: earlier, ...current } = mark ?? {};
        const previous = again ? (earlier ?? null) : mark ? (current as Mark) : null;
        const leaving: Mark = {
          id: moveId,
          state: "leaving",
          peer: { ...to, cwd: "" },
          at: new Date().toISOString(),
          left: null,
          carried: include,
          renamed: previous?.renamed,
          previous,
        };
        // The mark goes first: from here on nothing new starts, and what had started shows as busy.
        await writeMark(cwd(), sessionId, leaving);
        try {
          await release(sessionId);
          const { manifest, left } = await buildPackage({
            cwd: cwd(),
            folder: await workFolder(sessionId),
            dir: movesDir(profile(), moveId),
            sessionId,
            moveId,
            title,
            known,
            include,
            arrived: previous ?? undefined,
            signal: AbortSignal.timeout(LONG_MS),
          });
          const submodules = manifest.git?.submodules ?? false;
          await writeMark(cwd(), sessionId, { ...leaving, left, submodules });
          return { manifest };
        } catch (error) {
          await writeMark(cwd(), sessionId, previous);
          throw error;
        }
      });
    },
    "chat.move.land": async (command) => {
      const { manifest } = Land.parse(command);
      const signal = AbortSignal.timeout(SANDBOX_WAIT_MS);
      return { landed: await landPackage(host(), manifest, signal) };
    },
    "chat.move.landed": async (command) => {
      const { moveId, close } = Landed.parse(command);
      const signal = AbortSignal.timeout(SANDBOX_WAIT_MS);
      return { landed: await landedMove(host(), moveId, close ?? false, signal) };
    },
    "chat.move.settle": async (command) => {
      const input = Settle.parse(command);
      assertSessionId(input.sessionId);
      const settleHost = { cwd: cwd(), profile: profile(), workFolder, release };
      await inTurn(input.sessionId, () => settleMove(settleHost, input));
      return {};
    },
  };
}
