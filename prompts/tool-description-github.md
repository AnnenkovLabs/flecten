Work with GitHub pull requests of this project through the account the user is signed in to with `gh`. Local history stays with `git` in the shell; use this tool for everything that lives on GitHub. Without `number` an operation takes the pull request of the current branch.

See:
- `view`: state, checks, review threads with their ids, reviews and comments of a pull request. Start here before changing one.
- `list`: pull requests of the repository. `state` and `query` (GitHub search syntax) narrow it.
- `diff`: the patch. `logs`: the end of the failing check logs, or of one named `check`.

Move forward:
- `create`: push the current branch and open its pull request with your `title` and `body`; it appears in this chat. An open one is returned as it is. Commit first. Write the title and body for the reviewer: what changed for people, why, and how you checked it.
- `update`: change `title`, `body`, `base`, `draft`, `state` (`open` or `closed`), `labels` or `reviewers`.
- `comment`: write on the pull request. `reply`: answer the review thread `threadId`, and settle it with `resolved: true` once the code answers it.
- `review`: submit a `verdict` (`approve`, `request_changes`, `comment`) with `body` and `comments` on lines (`path`, `line`, `body`).
- `rerun`: run the failed checks again, or one named `check`.
- `merge`: needs `number`, `method` and the `headSha` from `view`. The user confirms it.
