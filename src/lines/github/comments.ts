import { Mutex } from "../../util/mutex";
import type { GitHub } from "./github";
import { Created } from "./schemas";
import { blank, threadKey } from "./store";
import { threadId } from "./wake";

export const OPEN = "https://annenkovlabs.github.io/flecten/open/";

/** The link that hands a finding back to the person's Flecten. Its fragment holds ids only. */
export function fixLink(lineId: string, repo: string, number: number, comment: number) {
  const fragment = new URLSearchParams({
    line: lineId,
    repo,
    number: String(number),
    comment: String(comment),
  });
  return `[Fix in Flecten](${OPEN}#${fragment})`;
}

/** The one comment a line keeps per issue or pull request. */
export class Comments {
  private writes = new Mutex();
  constructor(private gh: GitHub) {}

  private body(repo: string, number: number) {
    const record = this.gh.app.store.data.comments[threadKey(repo, number)];
    if (!record) return "";
    const line = this.gh.home.find(record.lineId);
    const parts = [record.text];
    if (record.pull && record.commentId)
      parts.push(fixLink(record.lineId, repo, number, record.commentId));
    if (record.block)
      parts.push(
        record.wrapped
          ? `<details><summary>Progress</summary>\n\n\`\`\`text\n${record.block}\n\`\`\`\n\n</details>`
          : `\`\`\`text\n${record.block}\n\`\`\``,
      );
    parts.push(`<sub>Flecten · ${line.book.line.name}</sub>`);
    return parts.filter(Boolean).join("\n\n");
  }

  /** Writes the line's text: the first call creates the comment, later calls edit it. */
  reply(lineId: string, repo: string, number: number, text: string, pull: boolean) {
    return this.writes.run(async () => {
      const { comments } = this.gh.app.store.data;
      const key = threadKey(repo, number);
      comments[key] ??= blank(lineId);
      const record = comments[key] ?? blank(lineId);
      record.text = text;
      record.pull = pull;
      record.updatedAt = Date.now();
      record.wrapped = record.settled && !!record.block;
      const token = await this.gh.app.repoToken(repo);
      const api = this.gh.app.api;
      if (record.commentId === undefined) {
        const { data } = await api.send(
          "POST",
          `/repos/${repo}/issues/${number}/comments`,
          token,
          Created,
          {
            body: { body: this.body(repo, number) },
          },
        );
        if (!data) throw new Error("GitHub did not post the comment.");
        record.commentId = data.id;
        await this.gh.app.store.save();
        const thread = this.gh.home
          .find(lineId)
          .book.threads.find((t) => t.id === threadId(repo, number));
        if (thread) thread.github = { commentId: data.id };
        // The link needs the comment's own id, so it is added once the comment exists.
        if (pull) await this.edit(repo, number);
        return data.html_url;
      }
      await this.edit(repo, number);
      await this.gh.app.store.save();
      return undefined;
    });
  }

  private async edit(repo: string, number: number) {
    const record = this.gh.app.store.data.comments[threadKey(repo, number)];
    if (!record?.commentId) return;
    await this.gh.app.api.send(
      "PATCH",
      `/repos/${repo}/issues/comments/${record.commentId}`,
      await this.gh.app.repoToken(repo),
      Created,
      { body: { body: this.body(repo, number) } },
    );
  }

  /** Rewrites the comment after the progress block changed. Nothing is created before the line has replied. */
  refresh(repo: string, number: number) {
    return this.writes.run(() => this.edit(repo, number));
  }
}
