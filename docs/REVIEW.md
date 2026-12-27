# Review

Review is a dedicated workspace tab that runs an independent code review of a chosen target and returns a short list of verified findings. This document describes the feature as it ships: what the user chooses, what a run does, and where the code lives.

## What the user chooses

A review is two choices: what to review and what to look for. Depth and models sit behind the settings toggle next to Start and keep their defaults otherwise. Nothing else is asked before a run.

### Target: what to review

The scope is picked in one of three ways, switched by a tumbler: recent changes on a rail, the agent's picks, or the user's own words. A folder that is not a git repository has no change history, so the first way is not offered there.

| Target | Resolves to |
|---|---|
| Uncommitted changes | Staged, unstaged, and untracked files against `HEAD` |
| Last commit | The most recent commit |
| Unpushed commits | Commits on top of the merge base with the upstream branch |
| Branch | Everything since the merge base with the default branch, uncommitted work included |
| Since last release | Everything since the newest full release tag reachable from `HEAD`, uncommitted work included |
| Commit or range | One revision is that commit alone. Two revisions, or `a..b`, are what the second has on top of their merge base |
| Paths | Files, folders, or globs with `*` and `**`, reviewed as they stand. Every area the agent picks is such a named set of paths |
| Agent session | The files a session wrote or removed: those that differ from `HEAD` as a change, the rest as they stand, with the session requests as intent. The first 200 are taken and the cap is noted |
| Description | The user's own words. Before the review, a read-only agent (`prompts/review/brief.md`) maps them to project paths, code keeps only the patterns that match real files, and the words become the note |
| Whole project | The repository, guided by lenses and the note |

The change rail is a timeline of the presets that can run here, from the oldest starting point on the left (the last release) to uncommitted work on the right. Presets that cannot run are left off the rail instead of being shown disabled. The highlighted stretch runs from the chosen start to where the change ends: the working tree for uncommitted work, the branch, and the release, the last commit for the last commit and unpushed commits. Under the rail the chosen preset shows its size (files, added and removed lines) and its detail: the commit subject, the upstream, the default branch, or the release tag, which also names the release stop. A commit or range is typed in a field the rail reveals on request. The merge base and the release tag are resolved by code, never by a model.

Release tags are names made of numbers and dots, with an optional `v` or `release-` prefix. Any suffix marks a pre-release, and pre-releases are skipped unless the project tags nothing else. When `HEAD` is the newest release and the tree is clean, the release before it is used, so the preset shows what the release brought instead of nothing.

Git is called with bounded output, a timeout, and cancellation. `core.quotePath=false`, `--no-ext-diff`, and `--no-textconv` keep paths readable and keep diff settings from running programs; a folder that is not trusted and whose git settings name programs gets no git at all. When git refuses or fails on a repository, the tab and the run show git's own words. In a shallow clone, a commit whose parent was not cloned is refused instead of being read as a new project. A typed revision that starts with a dash is rejected, because git would read it as an option. A target is capped at 400 files, and the cap is reported as a note on the run.

### Suggested scopes

A read-only agent (`prompts/review/suggest.md`) proposes three kinds of scopes: areas a person would name (authentication, dashboard, billing), lenses that fit the project (SEO only when public pages exist), and session scopes built from recent agent sessions in the project folder. Every suggested path is checked for existence before it is shown. When the agent proposes no sessions, the most recent sessions that wrote files are offered as they are.

Suggestions start on their own when the tab opens and the stored set is missing, failed, older than six hours, or older than the newest agent session. They run in the background and never block the tab: `review.suggest` starts them, `review.overview` returns them once they are ready, and the last set is stored with the project, so the tab opens with it. While the agent works, skeleton tiles hold the places of the picks over the shared surface shader (`LiveGlow`), the only WebGL scene on the tab, and skeleton keys stand in for the suggested lenses. A failed request says so in one line and keeps the raw reason in a tooltip. Until the user chooses, the agent's first area becomes the choice on the picks tab.

### Lenses: what to look for

Built-in lenses: correctness, security, performance, maintainability, tests, intent, adversarial, accessibility, SEO, contracts. Each is one file in `prompts/review/lenses/`.

The lenses form a switchboard: every key has its own light. The everyday lenses (correctness, security, performance, maintainability, tests) are always on the board, every other lens shows while it is on, and the rest of the built-in ones appear behind one key.

Custom lenses are written by the user (a title and instructions). They belong to the user, not to one project: the application keeps them in its own storage, offers them in every project, and sends them inline with the run. A lens the agent suggests can be turned on for the coming runs without being saved, or saved for good with one click.

### Mode: how to review

| Mode | Agents | Verification | Use for |
|---|---|---|---|
| Single | One reviewer covers all selected lenses | Self-recheck pass | Everyday changes; the default |
| Multi | One specialist per lens, in parallel | A fresh verifier checks every candidate | Larger or riskier changes |
| Swarm | Lenses by models by file shards, plus an adversarial reviewer | A verifier on a different model than the finder, then a judge that only summarizes | Releases, migrations, security-sensitive work |

The mode is a three-step depth tumbler behind the settings toggle next to Start, and the toggle shows the current depth as signal bars. The panel states the relative cost of each mode and the number of agents it starts. Swarm is never the default: a bigger panel costs several times more and mostly adds recall, while a stronger model or a second vendor is usually the cheaper win.

### Models and note

One to three models, set in the same panel as the depth. With more than one, reviewers are spread across them and a finding is verified by a model that did not raise it. If a selected model is unavailable the run says so and never substitutes another model silently.

The note is not typed in the setup. It carries the user's words of a described scope, or what the agent proposed to verify in a suggested session, and it is the only trusted instruction besides the prompts.

## Pipeline

1. Scope. Resolve the target with bounded git calls: file list, stats, unified diff, changed line ranges, base and head revisions. A described scope first asks the scope finder for path patterns and keeps the files they match. Skip binary, generated, lock, and submodule entries, and files that hold secrets by their purpose (`.env*`, keys, credentials), and record each skip; dependency and build folder names leave out only files git does not track. A change that ends at a commit is read from that commit, not from the working tree. Changes outside the open folder and a project list cut short are noted on the run. Read the rules files at the root (`REVIEW.md`, `AGENTS.md`, `CLAUDE.md`) from the base revision alone, following a link inside that revision, so a change cannot relax the rules it is reviewed under; the agents of a review get no other instructions from the project. Git attributes come from the base too, so a change cannot mark its own code as binary. A cut diff, a capped file list or a file too large to read makes the run incomplete. An untracked link is shown as the path it holds, never as the file behind it. Collect intent: the note, commit messages, the session request.
2. Plan. Turn mode, lenses, models, and scope size into assignments. Every file in scope is registered in the coverage ledger before any agent starts.
3. Review. Run reviewers in parallel as read-only subagents (read, grep, glob, lsp) in fresh sessions with a strict result schema.
4. Check. For every candidate: the file must exist or have been deleted by the change, the line range is clamped, the evidence quote is re-anchored in the file as it stood when the run started or in the lines the change removed, and overlap with changed lines is computed. A quote that cannot be found caps confidence at 50. Candidates are saved as each reviewer ends.
5. Verify (multi and swarm). Fresh verifier sessions decide confirmed, refuted, unresolved, or duplicate. A refutation without a quoted line is downgraded to unresolved.
6. Merge. Deduplicate after verification by location and root cause. Findings of different reviewers at one place that code cannot match go as pairs to the first model of the run, which says which are one defect. Agreement raises standing only when it comes from different models.
7. Score. Code computes the score, the verdict, and the coverage ledger. Models reason about issues and never compute scores.
8. Summarize (swarm). The judge writes the closing summary and cannot add or change findings.
9. Persist. The run is written atomically after every stage under `reviews/` in the project state root (`.flecten/` in the project, or `FLECTEN_STATE_DIR` when it is set), and the interface polls it with `review.get`.

Invariants:

- A reviewer that failed, timed out, or returned malformed output makes the run incomplete. It never counts as no findings.
- An unread file is listed as unreviewed. Bounded context is not coverage: a file counts as read when its patch is in the prompt in full or the reviewer opened it with `read`.
- Reviewed content is untrusted data in every prompt.
- A description that matches no project files ends the run as failed with that reason. The run never falls back to the whole project.
- An agent that fails is started once more by itself. An agent works at most an hour, and one that runs out of time or tokens still hands in what it has found.
- Stopping a run keeps what was verified so far and marks the run stopped.
- One run per project at a time. A second `review.start` is refused until the first run ends or is stopped.
- A stored run that still says running while nothing runs was cut off by a restart. It is settled as stopped the next time it is read.
- History keeps the newest 60 runs. Intended dismissals keep the newest 200.

## Budgets

Review agents are read-only subagents: `read`, `grep`, `glob`, and `lsp` are allowed, shell and writes are denied. Tokens bound what each agent may spend, with no turn cap.

| Agent | Tokens |
|---|---|
| Reviewer | 2,000,000 |
| Verifier | 1,000,000 |
| Judge | 200,000 |
| Suggester and scope finder | 500,000 |

When a patch does not fit its prompt, the reviewer is told where the whole diff lies under `reviews/`; the file is removed when the run ends.

At most `sessions.maxConcurrent` agents run at once (4 by default, never more than 8). Prompts are imported as text at build time, so the compiled agent carries them and reads nothing from disk. The scope finder of a described scope is paid by its run.

## Finding contract

```ts
type ReviewFinding = {
  id: string;
  title: string;
  severity: 'critical' | 'high' | 'medium' | 'low';
  confidence: 0 | 25 | 50 | 75 | 100;
  file: string;
  startLine: number;
  endLine: number;
  evidence: string; // verbatim quote, at most three lines
  body: string; // problem, trigger, consequence
  suggestion?: string;
  preExisting: boolean;
  // added by the pipeline
  lens: string;
  sources: { reviewer: string; model: string }[];
  anchored: boolean; // the quote was found in the file
  inChange: boolean; // the range touches changed lines
  verification: 'confirmed' | 'refuted' | 'unresolved' | 'duplicate' | 'unverified';
  verificationReason?: string;
  duplicateOf?: string; // the finding this one repeats
  triage: 'open' | 'fixing' | 'wrong' | 'intended' | 'later';
};
```

Shown by default: confirmed findings, and in single mode findings at confidence 75 or 100. Unresolved findings and critical or high findings at confidence 50 are shown as open questions. Refuted findings stay available in a collapsed list with the verifier's reason.

## Score and verdict

Each surviving finding costs points: critical 40, high 15, medium 5, low 1, multiplied by confidence, by 1.2 when different models raised it independently, and by 0.5 when it is unresolved. The score is 100 minus the total, floored at zero. The same findings always produce the same score.

The verdict comes from findings, not from prose: blocking with a confirmed critical finding, needs attention with a confirmed high finding or with an open question of critical or high severity, minor when only medium or low findings and questions remain, clean with none. An open question never blocks, and it never passes for a clean result either: someone still has to decide it. A run with failed reviewers or unreviewed files is flagged incomplete and can never be clean.

## Triage and fixing

- Open the file at the cited line.
- Dismiss with a reason: wrong, intended, or later. Intended dismissals are remembered per project and passed to later reviews as known decisions, so the same point is not raised again. A later finding under another title that quotes the same code, found once in the file, arrives already dismissed. The history lists the remembered decisions and reopens them, also after their run is gone.
- Fix with agent: selected findings open a new chat with `prompts/review/fix-handoff.md`. The agent treats findings as unverified input and verifies before it edits. Nothing is changed without this explicit step.
- A fix chat that cannot start leaves the findings as they were.
- Rounds: finishing a review of the same target from the same base again increments a round counter. From the third round the interface warns that review and fix loops stop paying off.

## Protocol

| Command | Fields | Reply |
|---|---|---|
| `review.overview` | none | `review.overview`: presets with their size, saved runs, remembered dismissals, and the latest suggestions |
| `review.suggest` | `model?`, `language?` | `review.suggestions`: starts the suggester in the background and returns what is known so far |
| `review.start` | `target`, `lenses`, `mode`, `models?`, `note?`, `language?` | `review.run`: the first snapshot, while reviewers run in the background |
| `review.get` | `id` | `review.run`: stages, jobs, coverage, findings, score, and verdict |
| `review.stop` | `id` | `review.run`: stops the agents and keeps what was verified |
| `review.list` | none | `review.runs`: saved run summaries, newest first |
| `review.triage` | `id`, `findingIds`, `triage` | `review.run`, plus `review.handoff` (the fix prompt for a new chat) when `triage` is `fixing` |
| `review.delete` | `id` | `review.runs` after the saved run is removed |
| `review.forget` | `file`, `title` | `review.overview` without that dismissal |
| `review.unsuggest` | none | `review.suggestions`: the running request is cancelled and the last finished set stays |

`language` is the interface language, so that titles, explanations, and suggestions come back in it. A described scope is the target `{ kind: "brief", text }`. A run never streams events. The interface polls `review.get` every 1.5 seconds while a run is active and gives up with an error when the run stops answering. The wire format is in [PROTOCOL.md](PROTOCOL.md).

## Prompt map

| File | Used by |
|---|---|
| `prompts/review/reviewer.md` | Every reviewer, in every mode |
| `prompts/review/mode-single.md` | The single reviewer |
| `prompts/review/mode-panel.md` | Specialists in multi and swarm |
| `prompts/review/lenses/` | One section per selected built-in lens |
| `prompts/review/verifier.md` | Verifier sessions in multi and swarm |
| `prompts/review/judge.md` | The closing summary in swarm |
| `prompts/review/suggest.md` | Scope suggestions |
| `prompts/review/brief.md` | The scope finder of a described scope |
| `prompts/review/fix-handoff.md` | The chat that fixes selected findings |

## Where the code lives

| Path | Responsibility |
|---|---|
| `shared/review.ts`, `review-run.ts`, `review-protocol.ts` | Zod schemas of targets, lenses, modes, runs, suggestions, and the commands |
| `shared/review-plan.ts`, `review-findings.ts` | Swarm shards and where a finding is shown, shared by the engine and the interface |
| `crates/review/src/` | The `review.*` commands, registered in `crates/app/src/` and `shell/agent-commands.json` |
| `crates/review/src/service/`, `storage/`, `overview.rs` | One run per project, atomic storage, history, dismissals, and what the tab shows before a run |
| `crates/review/src/scope/git.rs`, `refs.rs`, `change.rs`, `diff.rs` | Bounded read-only git, preset and range resolution, and diff parsing with string operations |
| `crates/review/src/scope/resolve.rs`, `mod.rs`, `filters.rs`, `patterns.rs`, `crates/review/src/sessions.rs` | Target to scope: files, skips, intent, project rules, path patterns, and agent session facts |
| `crates/review/src/agents/plan.rs`, `system.rs`, `user.rs`, `reports.rs` | Jobs per mode, prompt assembly within a patch budget, and the report schemas agents must return |
| `crates/review/src/runner/mod.rs`, `reviewers.rs`, `verifiers.rs` | The pipeline, budgets and the agent pool, reviewer and verifier stages |
| `crates/review/src/runner/checks.rs`, `merge.rs`, `crates/review/src/text.rs` | Deterministic checks of candidates, deduplication, and string helpers |
| `crates/review/src/agents/suggest.rs`, `brief.rs` | Background scope suggestions, and the scope finder of a described scope |
| `ui/src/lib/review/form.svelte.ts`, `setup.ts`, `lenses.ts` | The setup form: scope tab and its memory, target, lenses, suggested and custom lenses, mode, models; the rail order and suggestion freshness |
| `ui/src/lib/review/store.svelte.ts`, `host.ts`, `labels.ts` | Opening the tab, overview, suggestions, the active run with polling, history, triage, and every label shown |
| `ui/src/components/review/` | `ReviewPanel` (two columns), `ReviewSetup` with `ReviewScope` (`ReviewChangeRail`, `ReviewPicks`, `ReviewBrief`), `ReviewLenses` and `ReviewStart`, the shared `ReviewSegmented` tumbler, `ReviewRunView`, `ReviewFindingCard`, `ReviewHistory`, and their styles |
| `ui/src/lib/i18n/messages/*/review.ts`, `review-setup.ts` | The catalogs of the seven locales |
| `prompts/review/` | Reviewer, mode, lens, verifier, judge, suggester, scope finder, and fix handoff prompts |

Tests: `crates/review/tests/` runs the engine against real git repositories with a scripted child runner, and `tests/unit/review-ui.test.ts` covers the form, the store, the rail, and suggestion freshness. `tests/e2e/review.spec.ts` drives the real application through two scenarios: suggestions that arrive on their own with a saved lens, a dismissal, the history and the handoff to an agent, and a swarm picked from the settings toggle that ends with the judge's summary.

## Where the design comes from

| Decision | Source |
|---|---|
| Bug bar, comment rules, prefer no findings, fresh read-only session, merge base presets | Codex `/review` |
| Attack surface, four-question finding bar, calibration | codex-plugin-cc adversarial review, gstack |
| Confidence anchors, validation of every candidate, false-positive list | Anthropic code-review plugin, Compound Engineering |
| Entry point to sink tracing and security exclusions | Anthropic security-review, roborev, Trail of Bits |
| Conservative verifier: two grounds for refutation, protected subjects, asymmetric cost | Alibaba OCR, Compound Engineering, roborev |
| Judge each claim alone, dedupe after verification, rejected list | BMAD |
| Hunk obligations, exact quote validation, finder then fresh verifier | OpenQodex |
| Deterministic scoring | PR-AF |
| Coverage ledger, unread is not reviewed | Alibaba OCR, PR-Agent, code-review-graph, Trail of Bits |
| Review rules read from the base revision | Claude Code `REVIEW.md` |
| Reviewed content is untrusted | Kilo, PR-Agent, roborev |
| Intent as a first-class lens | Superpowers, Matt Pocock's code review skill, gstack plan audit |
| Maintainability lens | Cursor thermo-nuclear review, Fowler smells via Pocock |
| Tests lens and gate integrity | gstack, Compound Engineering |
| Cross-model panel, no silent fallback | gstack outside voice, agent-orchestration, Trail of Bits second opinion |
| Fix handoff treats findings as unverified | Plannotator, Superpowers |
| Veto on claims about unseen code | Kodus |
| Round cap, effort before harness size | HarnessEval, Dual Review |

The prompts are original text. The ideas are credited above.

## Deliberately left out

SARIF export, posting comments to pull requests, adapters for external review tools, automatic fixes without the user, and a reviewer per file by default.
