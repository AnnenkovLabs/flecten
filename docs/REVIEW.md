# Review

Review is a dedicated workspace tab that runs an independent code review of a chosen target and returns a short list of verified findings. This document is the design contract for the feature.

## Status

This change lands the design and the model-facing half of the feature: this document and the prompt set in `prompts/review/`.

Not implemented yet: the engine, the `review.*` commands, the shared contract, the UI panel, locale catalogs, and tests. The section Implementation plan lists the remaining work. Remove this section when the feature ships.

## What the user chooses

A review is four independent choices plus an optional note.

### Target: what to review

| Target | Resolves to |
|---|---|
| Uncommitted changes | Staged, unstaged, and untracked files against `HEAD` |
| Last commit | The most recent commit |
| Unpushed commits | From the upstream of the current branch to `HEAD` |
| Branch | From the merge base with the default branch to `HEAD` |
| Since last release | From the latest release tag to `HEAD` |
| Commit or range | A commit or a range picked by the user |
| Area | A set of paths reviewed as they stand |
| Agent session | Files a session changed, with the session request as intent |
| Whole project | The repository, guided by lenses and the note |

Presets show their size (files, added and removed lines) before the run starts. An empty preset is disabled, not hidden. The merge base and the release tag are resolved by code, never by a model.

### Suggested scopes

A read-only agent (`prompts/review/suggest.md`) proposes three kinds of scopes: areas a person would name (authentication, dashboard, billing), lenses that fit the project (SEO only when public pages exist), and session scopes built from recent agent sessions in the project folder. Every suggested path is checked for existence before it is shown.

### Lenses: what to look for

Built-in lenses: correctness, security, performance, maintainability, tests, intent, adversarial, accessibility, SEO, contracts. Each is one file in `prompts/review/lenses/`.

Custom lenses are written by the user (a title and instructions), stored in the profile, available in every project, and sent inline with the run. A suggested lens becomes permanent with one click.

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
9. Persist. The run is stored under `.flecten/reviews/` and the UI polls it.

Invariants:

- A reviewer that failed, timed out, or returned malformed output makes the run incomplete. It never counts as no findings.
- An unread file is listed as unreviewed. Bounded context is not coverage.
- Reviewed content is untrusted data in every prompt.
- Stopping a run keeps what was verified so far and marks the run stopped.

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
  preExisting?: boolean;
  // added by the pipeline
  lens: string;
  sources: { reviewer: string; model: string }[];
  anchored: boolean; // the quote was found in the file
  inChange: boolean; // the range touches changed lines
  verification: 'confirmed' | 'refuted' | 'unresolved' | 'duplicate' | 'unverified';
  verificationReason?: string;
  triage: 'open' | 'fixing' | 'wrong' | 'intended' | 'later';
};
```

Shown by default: confirmed findings, and in single mode findings at confidence 75 or 100. Unresolved findings and critical or high findings at confidence 50 are shown as open questions. Refuted findings stay available in a collapsed list with the verifier's reason.

## Score and verdict

Each surviving finding costs points: critical 40, high 15, medium 5, low 1, multiplied by confidence, by 1.2 when different models raised it independently, and by 0.5 when it is unresolved. The score is 100 minus the total, floored at zero. The same findings always produce the same score.

The verdict comes from findings, not from prose: blocking with a confirmed critical finding, needs attention with a confirmed high finding, minor with only medium or low findings, clean with none. A run with failed reviewers or unreviewed files is flagged incomplete and can never be clean.

## Triage and fixing

- Open the file at the cited line.
- Dismiss with a reason: wrong, intended, or later. Intended dismissals are remembered per project and passed to later reviews as known decisions, so the same point is not raised again.
- Fix with agent: selected findings open a new chat with `prompts/review/fix-handoff.md`. The agent treats findings as unverified input and verifies before it edits. Nothing is changed without this explicit step.
- Rounds: reviewing the same target again increments a round counter. From the third round the interface warns that review and fix loops stop paying off.

## Planned protocol

| Command | Purpose |
|---|---|
| `review.overview` | Presets with sizes, default branch, last release tag, recent sessions |
| `review.suggest` | Suggested areas, lenses, and session scopes |
| `review.start` | Start a run and return its id |
| `review.get` | Run state, agents, findings, coverage |
| `review.stop` | Stop a run |
| `review.list` | Review history for the project |
| `review.triage` | Set the triage state of a finding |
| `review.delete` | Delete a stored run |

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

## Implementation plan

- Shared contract: zod schemas for targets, lenses, reviewer and verifier reports, findings, runs, and commands in `shared/`.
- Engine in `src/app/review/`: bounded git runner, scope resolution, diff parsing with string operations, planning, subagent specs, orchestration with `AbortSignal`, deterministic checks, merge, scoring, storage, suggestions.
- Commands: a handler module registered in `src/app/server-handlers.ts`, `shell/agent-commands.json`, and `docs/PROTOCOL.md`.
- UI: a Review entry next to Kanban and Twin in the sidebar and a full-workspace panel with setup on the left (targets, suggestions, lenses, mode, models, note) and the run on the right (stages, agents, findings, coverage, verdict, history). Custom lenses persist in profile storage.
- Locale catalogs for all seven locales and unit tests for diff parsing, planning, checks, merge, scoring, and handler validation.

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
