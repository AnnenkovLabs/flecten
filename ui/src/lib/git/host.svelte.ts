import { setContext } from "svelte";
import {
  clearComposerDraft,
  composerDrafts,
  handOver,
  writeComposerDraft,
} from "../composer/drafts.svelte";
import { showLinksInApp } from "../link-tags/open";
import type { RunStore } from "../run.svelte";
import { toast } from "../toast.svelte";
import { pullNumber } from "./pull-address";
import { GitStore, gitKey } from "./store.svelte";

export function createGitRuntime(
  run: RunStore,
  showChat: () => void,
  openPullPanel: () => void,
): GitStore {
  const git = new GitStore({
    sessionId: () => run.sessionId(),
    openPull: (number) => {
      openPullPanel();
      void git.showPull(number);
    },
    openChat: (sessionId) => {
      run.newTask();
      run.ensureSession(sessionId);
      showChat();
    },
    draft: (text) => {
      const task = composerDrafts.task;
      const written = composerDrafts.values[task]?.trimEnd();
      showChat();
      writeComposerDraft(written ? `${written}\n\n${text}` : text, [], task);
      composerDrafts.insertion++;
    },
  });
  setContext(gitKey, git);
  showLinksInApp((href) => {
    const number = pullNumber(git.status, href, true);
    if (number) git.openPull(number);
    return number !== null;
  });
  $effect(() => git.start());
  $effect(() => {
    // Another chat may work in another folder.
    void run.activeTask;
    void git.showPull(null);
    void git.refresh();
  });
  return git;
}

/** Sends a first message to a new worktree. The draft stays in the composer until it is ready. */
export function submitIsolated(
  git: GitStore,
  run: RunStore,
  args: Parameters<RunStore["submit"]>,
): false {
  void git.isolate().then((sessionId) => {
    if (!sessionId) return void (git.error && toast.error(git.error));
    if (run.sessionId() !== null) return;
    run.ensureSession(sessionId);
    const task = composerDrafts.task;
    // Text typed while the worktree was being prepared stays for the next message.
    const document = composerDrafts.documents[task];
    if (document?.text !== args[0]) return void run.submit(...args);
    const sent = { document, attachments: composerDrafts.attachments[task] ?? [] };
    if (handOver(sent, () => run.submit(...args)) !== false) clearComposerDraft(task);
  });
  return false;
}
