import { z } from "zod";
import type { GitHub } from "./github";

const Settings = z.object({
  repository: z.object({
    mergeCommitAllowed: z.boolean(),
    squashMergeAllowed: z.boolean(),
    rebaseMergeAllowed: z.boolean(),
    viewerDefaultMergeMethod: z.enum(["MERGE", "SQUASH", "REBASE"]),
  }),
});
const QUERY = `query($owner: String!, $name: String!) {
  repository(owner: $owner, name: $name) {
    mergeCommitAllowed squashMergeAllowed rebaseMergeAllowed viewerDefaultMergeMethod
  }
}`;
const NAMES = { MERGE: "merge", SQUASH: "squash", REBASE: "rebase" } as const;

/** The merge methods the repository allows, and the one it uses when nobody chooses. */
export async function mergeMethods(gh: GitHub, repo: string) {
  const [owner, name] = repo.split("/");
  const { repository } = await gh.graphql(repo, QUERY, { owner, name }, Settings);
  const allowed = [
    ...(repository.mergeCommitAllowed ? ["merge" as const] : []),
    ...(repository.squashMergeAllowed ? ["squash" as const] : []),
    ...(repository.rebaseMergeAllowed ? ["rebase" as const] : []),
  ];
  return { allowed, usual: NAMES[repository.viewerDefaultMergeMethod] };
}
