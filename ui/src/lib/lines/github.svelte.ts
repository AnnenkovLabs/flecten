import { z } from "zod";
import { type LinesGitHubState, LinesGitHubStateSchema } from "../../../../shared/lines";
import { openExternal, requestAgent } from "../desktop";
import { t } from "../i18n.svelte";

const WAIT_MS = 10 * 60_000;
const POLL_MS = 2000;
const address = z.object({ url: z.string() });
const pullSchema = z.object({
  repo: z.string(),
  number: z.number().int().positive(),
  title: z.string(),
  url: z.string(),
  state: z.literal("open"),
});
const commentSchema = z.object({
  url: z.string(),
  author: z.string(),
  text: z.string(),
});
export type GitHubPull = z.infer<typeof pullSchema>;
export type GitHubComment = z.infer<typeof commentSchema>;

const NAME = "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789_.-";
/** `owner/name` with the characters GitHub accepts: the one format check before a name builds a link. */
export function validRepo(name: string) {
  const parts = name.split("/");
  return (
    parts.length === 2 &&
    parts.every(
      (part) =>
        part.length > 0 &&
        part.length <= 100 &&
        part !== "." &&
        part !== ".." &&
        [...part].every((char) => NAME.includes(char)),
    )
  );
}
export const issueLink = (repo: string, number: number) =>
  `https://github.com/${repo}/issues/${number}`;
const message = (error: unknown) => (error instanceof Error ? error.message : String(error));

/** Opens a link in the browser, but only a GitHub page or a page of this computer. */
export async function openLink(url: string) {
  const parsed = URL.canParse(url) ? new URL(url) : undefined;
  const local = parsed?.protocol === "http:" && parsed.hostname === "127.0.0.1";
  if (!parsed || (!local && !(parsed.protocol === "https:" && parsed.hostname === "github.com")))
    throw new Error(t("The core returned an invalid response."));
  await openExternal(parsed.href);
}

/** The person's GitHub App as the core reports it, and the wait while GitHub creates it. */
export class GitHubStore {
  data = $state.raw<LinesGitHubState>();
  waiting = $state(false);
  error = $state("");
  /** Where to delete the App on GitHub, shown after Disconnect. */
  removeUrl = $state("");
  #timer: ReturnType<typeof setInterval> | undefined;

  async refresh() {
    try {
      const response = await requestAgent({ type: "lines.github.state" });
      this.data = z.object({ github: LinesGitHubStateSchema }).parse(response).github;
      return true;
    } catch (error) {
      this.error = message(error);
      return false;
    }
  }

  async connect() {
    this.error = "";
    this.removeUrl = "";
    try {
      const { url } = address.parse(await requestAgent({ type: "lines.github.connect" }));
      await openLink(url);
    } catch (error) {
      this.error = message(error);
      return;
    }
    this.stop();
    this.waiting = true;
    const until = Date.now() + WAIT_MS;
    this.#timer = setInterval(() => {
      void this.refresh().then(() => {
        if (this.data?.connected || Date.now() > until) this.stop();
      });
    }, POLL_MS);
  }

  stop() {
    clearInterval(this.#timer);
    this.#timer = undefined;
    this.waiting = false;
  }

  async disconnect() {
    this.error = "";
    try {
      const { url } = address.parse(await requestAgent({ type: "lines.github.disconnect" }));
      this.removeUrl = url;
      await this.refresh();
    } catch (error) {
      this.error = message(error);
    }
  }

  async login(login: string) {
    this.error = "";
    try {
      await requestAgent({ type: "lines.github.login", login });
      await this.refresh();
    } catch (error) {
      this.error = message(error);
    }
  }

  addRepositories() {
    const slug = this.data?.appSlug;
    if (slug)
      void openLink(`https://github.com/apps/${encodeURIComponent(slug)}/installations/new`);
  }

  async pulls(lineId: string, repo: string) {
    const response = await requestAgent({ type: "lines.github.pulls", lineId, repo });
    return z.object({ pulls: z.array(pullSchema) }).parse(response).pulls;
  }

  async comment(lineId: string, repo: string, id: number) {
    const response = await requestAgent({ type: "lines.github.comment", lineId, repo, id });
    return z.object({ comment: commentSchema }).parse(response).comment;
  }
}
