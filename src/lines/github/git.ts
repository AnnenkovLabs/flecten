import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { productEnv } from "../../../shared/environment.cjs";
import { gitBaseEnvironment, runGit } from "../../store/checkpoints/shadow-git";
import type { GitHub } from "./github";
import type { Pull } from "./schemas";

const TIMEOUT = 120_000;
export const gitUrl = (repo: string) =>
  `${(productEnv("GITHUB_GIT") ?? "https://github.com/") + repo}.git`;

/** Credentials travel in the environment of the one git process, never in a URL or an argument. */
function authorization(token: string) {
  const basic = Buffer.from(`x-access-token:${token}`).toString("base64");
  return {
    GIT_CONFIG_COUNT: "1",
    GIT_CONFIG_KEY_0: "http.extraHeader",
    GIT_CONFIG_VALUE_0: `Authorization: Basic ${basic}`,
  };
}

/** The author and committer of every commit the runtime makes: the App's bot account. */
export function botIdentity(gh: GitHub) {
  const bot = gh.app.app;
  if (!bot) throw new Error("GitHub is not connected.");
  const email = `${bot.id}+${bot.botLogin}@users.noreply.github.com`;
  return {
    GIT_AUTHOR_NAME: bot.botLogin,
    GIT_AUTHOR_EMAIL: email,
    GIT_COMMITTER_NAME: bot.botLogin,
    GIT_COMMITTER_EMAIL: email,
  };
}

export interface GitOut {
  ok: boolean;
  stdout: string;
  stderr: string;
}

/**
 * A throwaway bare repository. Objects of the person's repository are read through `alternates`;
 * every object, index and ref the runtime writes lands here, so the person's checkout, branches,
 * index and hooks are never touched.
 */
export class Scratch {
  private constructor(
    readonly dir: string,
    readonly root: string,
  ) {}

  static async open(alternates?: string) {
    const root = await mkdtemp(join(tmpdir(), "flecten-github-"));
    const scratch = new Scratch(join(root, "repo.git"), root);
    // An empty template keeps hooks from the person's git setup out of this repository.
    const made = await scratch.exec(["init", "--bare", "--template=", scratch.dir], root, {});
    if (!made.ok) throw new Error("Could not prepare a temporary repository.");
    if (alternates)
      await Bun.write(
        join(scratch.dir, "objects", "info", "alternates"),
        `${join(alternates, "objects")}\n`,
      );
    return scratch;
  }

  private async exec(
    args: string[],
    cwd: string,
    env: Record<string, string>,
    input?: string,
  ): Promise<GitOut> {
    const out = await runGit(
      "git",
      args,
      cwd,
      {
        ...gitBaseEnvironment(),
        GIT_TERMINAL_PROMPT: "0",
        GIT_CONFIG_NOSYSTEM: "1",
        GIT_CONFIG_GLOBAL: "/dev/null",
        ...env,
      },
      {
        deadline: Date.now() + TIMEOUT,
        maxOutputBytes: 32 * 1024 * 1024,
        ...(input === undefined ? {} : { input }),
      },
    );
    return {
      ok: out.code === 0 && !out.timedOut,
      stdout: out.stdout.toString("utf8"),
      stderr: out.stderr,
    };
  }

  /** Runs git against this repository, from `cwd` when the command needs a work tree. */
  run(args: string[], env: Record<string, string> = {}, cwd = this.dir) {
    return this.exec(args, cwd, { GIT_DIR: this.dir, ...env });
  }

  fetch(repo: string, token: string, refspec: string) {
    return this.run(["fetch", "--no-tags", gitUrl(repo), refspec], authorization(token));
  }
  push(repo: string, token: string, refspec: string) {
    return this.run(["push", gitUrl(repo), refspec], authorization(token));
  }

  /** Copies the objects behind `ref` into another repository. No ref, index, checkout or hook of it is touched. */
  export(gitDir: string, ref: string) {
    return this.exec(
      ["fetch", "--no-write-fetch-head", "--no-auto-gc", "--no-tags", this.dir, ref],
      this.root,
      { GIT_DIR: gitDir },
    );
  }

  async close() {
    await rm(this.root, { recursive: true, force: true });
  }
}

/** The files a trial merge of the pull request's head into its base would conflict on. */
export async function conflictFiles(gh: GitHub, repo: string, pull: Pull) {
  const token = await gh.app.repoToken(repo);
  const scratch = await Scratch.open();
  try {
    const head = await scratch.fetch(repo, token, `+refs/heads/${pull.head.ref}:refs/heads/head`);
    const base = await scratch.fetch(repo, token, `+refs/heads/${pull.base.ref}:refs/heads/base`);
    if (!head.ok || !base.ok) return [];
    const merged = await scratch.run([
      "merge-tree",
      "--write-tree",
      "--name-only",
      "--no-messages",
      "base",
      "head",
    ]);
    // Exit 1 means conflicts; the first line is a tree, then the conflicted names, then a blank line.
    return merged.stdout.split("\n\n")[0]?.split("\n").slice(1).filter(Boolean) ?? [];
  } finally {
    await scratch.close();
  }
}
