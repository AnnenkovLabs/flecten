# Sandboxes

A sandbox is an isolated place for one agent to work: a git worktree of the project on its own branch, with its own block of ports, its own file checkpoints and its own shell snapshots. Several agents change the same repository at once, and none of them touches the checkout the user works in until the work is applied or merged.

| Part | What it is |
|---|---|
| Worktree | `~/.flecten/worktrees/<repository>-<hash>/<id>` on branch `flecten/<id>`, cut from the commit the checkout is on. Uncommitted work of the checkout is not carried over |
| Ports | Ten ports leased to the sandbox. The first one is exported as `FLECTEN_PORT` and `PORT` |
| Checkpoints | File checkpoints in `.flecten/checkpoints` and shell snapshots in `.flecten/shadow` inside the worktree, so an undo in one sandbox never touches another |
| Boundary | The sandbox policy and the OS sandbox are rooted at the worktree. The shared git directory stays writable, because git keeps the index and the objects of every worktree there |

## Who works in a sandbox

**A subagent.** A definition asks for it in its frontmatter, the same way Claude Code does:

```markdown
---
name: builder
description: Implements one self-contained change
allowed-tools: [read, grep, glob, write, edit, bash]
permissions:
  - action: write
    policy: allow
budget:
  maxTokens: 400000
isolation: worktree
---
Implement what is asked and verify it.
```

The project setting `sandboxes.subagents` does the same for every subagent that can write (`write`, `edit`, `apply_patch`, `bash`, `terminal`); read-only subagents have nothing to isolate. The child is told where it works and which ports are its own. When it finishes:

- a sandbox that changed nothing disappears with its branch;
- otherwise everything in it is committed on `flecten/<id>`, the sandbox stays, and the report of the child says how many files changed and how to bring them in (`git merge --squash flecten/<id>`).

A file that the agent wrote itself (`write`, `edit`, `apply_patch`, `notebook_edit`) and that git ignores is a change too: the sandbox stays and cannot be removed without force. Such a file is on no branch and in no patch, so it is read in the worktree. What commands made in ignored folders, such as `node_modules` or build output, does not count.

Parallel `task` calls therefore never write to the same files, and the parent decides what reaches the checkout.

**A chat.** `sandboxes.create` cuts a sandbox and returns a `sessionId`; the first `run` with that id starts a chat whose agents read, write and run commands in the worktree. Subagents of such a chat work in the same folder, or in a sandbox cut from it when they are isolated. The history of the chat stays in the project, so it survives the removal of the worktree.

**The agent of a chat.** When the user or the project instructions ask for a worktree, the Talker, the Worker or a single agent moves the chat itself. These tools are rare (group `worktree`):

| Tool | What it does |
|---|---|
| `worktree_enter` (`name?` or `path?`) | A new sandbox, or with `path` an existing worktree of the repository as git lists it |
| `worktree_leave` (`action` `keep` or `remove`, `discardChanges?`) | Back to the project folder. `remove` refuses with the changed files and unmerged commits unless `discardChanges` is true |
| `worktree_list` | Sandboxes of the project and the user's other worktrees |
| `worktree_apply` (`id`) | `sandboxes.apply` |
| `worktree_remove` (`id`, `discardChanges?`) | Removes a sandbox nobody works in |

The folder of a run is fixed when it starts: tool context, system prompt, diagnostics and terminals all hold it. So a chat that is running moves when its run ends. Until then it may change nothing (the permission layer refuses writes and commands), after it the session is rebuilt from its journal in the new folder and an internal run continues the task, so the user never has to say "go on". A run the user stopped, or one that failed, moves and stays quiet. The move is refused while subagents or background commands run, and in a Lines chat. What binds a chat to its folder is `owner.sessionId` of the sandbox record, written at once, so a restart lands in the new folder too.

A worktree the user made is recorded as `external`. Leaving keeps it, `sandboxes.remove` only forgets it, and it is never applied or committed by Flecten.

The changes view, checkpoints, git status and branch menu of the chat follow it. The files pane still shows the project folder, as it does for every sandboxed chat.

## Getting the work back

| Way | What happens |
|---|---|
| `sandboxes.apply` | Everything the sandbox changed is applied to the working tree of the checkout as uncommitted changes, whole or not at all. When the patch does not fit, nothing changes and the answer carries what git said |
| `git merge`, `git cherry-pick` | The branch is an ordinary branch of the repository |
| `sandboxes.remove` | Removes the worktree and the branch. Work that exists nowhere else is refused: a sandbox may go when it is unchanged, applied, or merged into what the checkout is on. `force` discards it on purpose |

A worktree folder deleted by hand is noticed by `sandboxes.list`: the record is dropped, the port lease is released, and the branch stays, because nobody can tell any more what it holds.

## Preparing a sandbox

A fresh worktree holds only tracked files. Two project files make it runnable:

- `.worktreeinclude` lists, in `.gitignore` syntax, ignored files to copy from the checkout, such as `.env`. Only files that git ignores are copied; tracked files are already there, symlinks are never followed, and a copy uses copy-on-write where the file system has it. The file name and syntax are the ones Claude Code and Conductor use. At most 2000 files and 256 MB are copied; `worktree_list` says how many were left out.
- `.flecten/sandbox.json` names commands to run once in a new sandbox, in order:

```json
{ "setup": ["bun install --frozen-lockfile"], "setupTimeoutSeconds": 300 }
```

Setup runs only in a trusted project. A failing command removes the sandbox and reports the end of its output. Dependencies are installed per sandbox on purpose: a `node_modules` folder shared by symlink breaks bundlers that resolve real paths and lets one agent change the packages of another.

Commands of a sandbox see these variables:

| Variable | Value |
|---|---|
| `FLECTEN_PORT`, `PORT` | First port of the block |
| `FLECTEN_PORT_COUNT` | Size of the block, `10` |
| `FLECTEN_SANDBOX` | Id of the sandbox |
| `FLECTEN_SANDBOX_PATH` | Folder of the worktree |
| `FLECTEN_ROOT_PATH` | Top folder of the checkout |

Some dev servers ignore `PORT` (Vite reads `--port`), so the prompt of the agent also names the port.

## Ports

Blocks are taken from `4000` to `31999`: above common system ports and below the ranges operating systems hand out for outgoing connections. A block that holds a port browsers refuse (such as `6000` or `6667`) is never used. A lease is a file in `~/.flecten/ports` created with an exclusive open, so two processes cannot take the same block; before a block is handed out, each of its ports is bound on `127.0.0.1` and `::1`. The lease of a process that is gone is free to take. A sandbox asks for the same block again after a restart, so the address of its dev server stays the same while the block is free.

## Settings

```json
{ "sandboxes": { "subagents": true, "root": "/mnt/fast/worktrees" } }
```

| Key | Default | Meaning |
|---|---|---|
| `sandboxes.subagents` | `false` | Every subagent that can write works in its own sandbox |
| `sandboxes.root` | per repository under `~/.flecten/worktrees` | Folder for worktrees |

`FLECTEN_SANDBOX_HOME` moves both `~/.flecten/worktrees` and `~/.flecten/ports`, for tests and CI.

## Decisions

- **Worktrees live outside the repository.** A tree nested in the project is picked up by test runners, bundlers and file watchers started from the project root.
- **A branch, never a detached HEAD.** Commits on a branch are the unit that is merged, reviewed and kept; `flecten/<id>` cannot collide with a branch that is checked out elsewhere.
- **The base is a fixed commit.** A sandbox starts from what git has; uncommitted work of the user is neither copied nor stashed.
- **One writer per repository.** Creating and removing worktrees and branches is serialized, so parallel sandboxes do not meet on a git lock; reads take no optional locks.
- **A failing `post-checkout` hook does not cost the sandbox.** Git registers the worktree before the hook runs. Sandbox commits skip hooks and signing: hooks expect the dependencies of the checkout, and signing would prompt.
- **Harness state is excluded once per repository.** When a project opens, the content of `.flecten/` and `.flecten-scratch/` are added to `info/exclude` of the shared git directory, except `skills`, `agents`, `modules` and `sandbox.json`, which people share. State such as transcripts and keys never reaches `git status` or a sandbox commit.

## Limits

- Sandboxes that hold work are never removed automatically, so they accumulate until they are removed.
- A sandbox cut for a subagent of a sandboxed chat is recorded in that chat's worktree, not in the list of the project.
- Submodules and Git LFS are not handled specially. Git 2.31 or newer is required.

## Verification

`crates/exec/tests/worktrees.rs` and `worktree_work.rs` cover the lifecycle against real repositories: base commit, unchanged removal, commit, apply, conflict, merge, force, parallel creation, a failing hook, the include list and setup. `crates/exec/tests/worktree_ports.rs` covers leases. `tests/integration/sandbox-subagent.test.ts` runs an isolated subagent end to end and exercises the client commands. `crates/app/tests/sandboxes.rs` covers the binding of a chat, the environment of its commands and the folder a subagent inherits. `tests/integration/agent-worktree-plan.test.ts` runs a chat that enters a worktree and continues there, and the refusals to lose work.
