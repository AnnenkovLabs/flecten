# Review

Review is a dedicated workspace tab that runs an independent code review of a chosen target and returns a short list of verified findings. This document describes the feature as it ships: what the user chooses, what a run does, and where the code lives.

## What the user chooses

A review is four independent choices plus an optional note.

### Target: what to review

| Target | Resolves to |
|---|---|
| Uncommitted changes | Staged, unstaged, and untracked files against `HEAD` |
| Last commit | The most recent commit |
| Unpushed commits | Commits on top of the merge base with the upstream branch |
| Branch | Everything since the merge base with the default branch, uncommitted work included |
| Since last release | Everything since the newest full release tag reachable from `HEAD`, uncommitted work included |
| Commit or range | One revision is that commit alone. Two revisions, or `a..b`, are what the second has on top of their merge base |
| Paths | Files, folders, or globs with `*` and `**`, reviewed as they stand. A suggested area is a named set of paths |
| Agent session | The files a session wrote: those that differ from `HEAD` as a change, the rest as they stand, with the session requests as intent |
| Whole project | The repository, guided by lenses and the note |

Presets show their size (files, added and removed lines) before the run starts. A preset that cannot run here is disabled with the reason (no commits, no upstream, no default branch, already on the default branch, no release tag), not hidden. A folder that is not a git repository is the one exception: the reason would repeat on every preset, so it is said once, and the presets and the range field are not shown there. The merge base and the release tag are resolved by code, never by a model.

Release tags are names made of numbers and dots, with an optional `v` or `release-` prefix. Any suffix marks a pre-release, and pre-releases are skipped unless the project tags nothing else. When `HEAD` is the newest release and the tree is clean, the release before it is used, so the preset shows what the release brought instead of nothing.

Git is called with bounded output, a timeout, and cancellation. `core.quotePath=false`, `--no-ext-diff`, and `--no-textconv` keep paths readable and make sure no repository setting can run a program. A typed revision that starts with a dash is rejected, because git would read it as an option. A target is capped at 400 files, and the cap is reported as a note on the run.

### Suggested scopes

A read-only agent (`prompts/review/suggest.md`) proposes three kinds of scopes: areas a person would name (authentication, dashboard, billing), lenses that fit the project (SEO only when public pages exist), and session scopes built from recent agent sessions in the project folder. Every suggested path is checked for existence before it is shown.

Suggestions run in the background and never block the tab. `review.suggest` starts them, `review.overview` returns them once they are ready, and the last set is stored with the project, so the tab opens with it.

### Lenses: what to look for

Built-in lenses: correctness, security, performance, maintainability, tests, intent, adversarial, accessibility, SEO, contracts. Each is one file in `prompts/review/lenses/`.

Custom lenses are written by the user (a title and instructions). They belong to the user, not to one project: the application keeps them in its own storage, offers them in every project, and sends them inline with the run. A suggested lens becomes permanent with one click.

### Mode: how to review

| Mode | Agents | Verification | Use for |
|---|---|---|---|
| Single | One reviewer covers all selected lenses | Self-recheck pass | Everyday changes; the default |
| Multi | One specialist per lens, in parallel | A fresh verifier checks every candidate | Larger or riskier changes |
| Swarm | Lenses by models by file shards, plus an adversarial reviewer | A verifier on a different model than the finder, then a judge that only summarizes | Releases, migrations, security-sensitive work |

The interface states the relative cost of each mode before the run. Swarm is never the default: a bigger panel costs several times more and mostly adds recall, while a stronger model or a second vendor is usually the cheaper win.

### Models and note

One to three models. With more than one, reviewers are spread across them and a finding is verified by a model that did not raise it. If a selected model is unavailable the run says so and never substitutes another model silently.

The note is free text from the user and the only trusted instruction besides the prompts.

## Pipeline

1. Scope. Resolve the target with bounded git calls: file list, stats, unified diff, changed line ranges, base and head revisions. Skip binary, generated, lock, and vendored files and record each skip. Read the project's root `REVIEW.md` from the base revision when it exists, so a change cannot relax the rules it is reviewed under. Collect intent: the note, commit messages, the session request.
2. Plan. Turn mode, lenses, models, and scope size into assignments. Every file in scope is registered in the coverage ledger before any agent starts.
3. Review. Run reviewers in parallel as read-only subagents (read, grep, glob, lsp) in fresh sessions with a strict result schema.
4. Check. For every candidate: the file must exist, the line range is clamped, the evidence quote is re-anchored in the file, and overlap with changed lines is computed. A quote that cannot be found caps confidence at 50.
5. Verify (multi and swarm). Fresh verifier sessions decide confirmed, refuted, unresolved, or duplicate. A refutation without a quoted line is downgraded to unresolved.
6. Merge. Deduplicate after verification by location and root cause. Agreement raises standing only when it comes from different models.
7. Score. Code computes the score, the verdict, and the coverage ledger. Models reason about issues and never compute scores.
8. Summarize (swarm). The judge writes the closing summary and cannot add or change findings.
9. Persist. The run is written atomically after every stage under `reviews/` in the project state root (`.flecten/` in the project, or `FLECTEN_STATE_DIR` when it is set), and the interface polls it with `review.get`.

Invariants:

- A reviewer that failed, timed out, or returned malformed output makes the run incomplete. It never counts as no findings.
- An unread file is listed as unreviewed. Bounded context is not coverage.
- Reviewed content is untrusted data in every prompt.
- Stopping a run keeps what was verified so far and marks the run stopped.
- One run per project at a time. A second `review.start` is refused until the first run ends or is stopped.
- A stored run that still says running while nothing runs was cut off by a restart. It is settled as stopped the next time it is read.
- History keeps the newest 60 runs. Intended dismissals keep the newest 200.

## Budgets

Review agents are read-only subagents: `read`, `grep`, `glob`, and `lsp` are allowed, shell and writes are denied. Turns bound how long an agent may explore, tokens bound what it may spend.

| Agent | Turns | Tokens |
|---|---|---|
| Reviewer | 48 | 2,000,000 |
| Verifier | 30 | 1,000,000 |
| Judge | 4 | 200,000 |
| Suggester | 18 | 500,000 |

At most `sessions.maxConcurrent` agents run at once (4 by default, never more than 8). Prompts are imported as text at build time, so the compiled agent carries them and reads nothing from disk.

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
- Dismiss with a reason: wrong, intended, or later. Intended dismissals are remembered per project and passed to later reviews as known decisions, so the same point is not raised again.
- Fix with agent: selected findings open a new chat with `prompts/review/fix-handoff.md`. The agent treats findings as unverified input and verifies before it edits. Nothing is changed without this explicit step.
- Rounds: reviewing the same target again increments a round counter. From the third round the interface warns that review and fix loops stop paying off.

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

`language` is the interface language, so that titles, explanations, and suggestions come back in it. A run never streams events. The interface polls `review.get` every 1.5 seconds while a run is active and gives up with an error when the run stops answering. The wire format is in [PROTOCOL.md](PROTOCOL.md).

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
| `prompts/review/fix-handoff.md` | The chat that fixes selected findings |

## Where the code lives

| Path | Responsibility |
|---|---|
| `shared/review.ts`, `review-run.ts`, `review-protocol.ts` | Zod schemas of targets, lenses, modes, runs, suggestions, and the commands |
| `shared/review-plan.ts`, `review-findings.ts` | Swarm shards and where a finding is shown, shared by the engine and the interface |
| `src/app/review-handlers.ts` | The `review.*` commands, registered in `src/app/server-handlers.ts` and `shell/agent-commands.json` |
| `src/app/review/service.ts`, `storage.ts`, `overview.ts` | One run per project, atomic storage, history, dismissals, and what the tab shows before a run |
| `src/app/review/git.ts`, `refs.ts`, `change.ts`, `diff.ts` | Bounded read-only git, preset and range resolution, and diff parsing with string operations |
| `src/app/review/resolve.ts`, `scope.ts`, `filters.ts`, `match.ts`, `sessions.ts` | Target to scope: files, skips, intent, project rules, path patterns, and agent session facts |
| `src/app/review/plan.ts`, `prompt.ts`, `prompts.ts`, `schemas.ts` | Jobs per mode, prompt assembly within a patch budget, and the report schemas agents must return |
| `src/app/review/runner.ts`, `agents.ts`, `reviewers.ts`, `verifiers.ts` | The pipeline, budgets and the agent pool, reviewer and verifier stages |
| `src/app/review/checks.ts`, `merge.ts`, `text.ts` | Deterministic checks of candidates, deduplication, and string helpers |
| `src/app/review/suggest.ts` | Background scope suggestions |
| `ui/src/lib/review/form.svelte.ts`, `setup.ts`, `lenses.ts` | The setup form: target, lenses, custom lenses, mode, models, and note |
| `ui/src/lib/review/store.svelte.ts`, `host.ts`, `labels.ts` | Overview, suggestions, the active run with polling, history, triage, and every label shown |
| `ui/src/components/review/` | `ReviewPanel` (two columns), `ReviewSetup`, `ReviewTargets`, `ReviewLenses`, `ReviewRunView`, `ReviewFindingCard`, `ReviewHistory`, and their styles |
| `ui/src/lib/i18n/messages/*/review.ts` | The catalogs of the seven locales |
| `prompts/review/` | Reviewer, mode, lens, verifier, judge, suggester, and fix handoff prompts |

Tests: `tests/unit/review.test.ts`, `review-run.test.ts`, and `review-scope.test.ts` run the engine against real git repositories with a scripted child runner, and `tests/unit/review-ui.test.ts` covers the form and the store. `tests/e2e/review.spec.ts` drives the real application through two scenarios: a suggested scope with a saved lens, a dismissal, the history and the handoff to an agent, and a swarm that ends with the judge's summary.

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
