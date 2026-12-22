# Review

A review changes nothing unless the user asked for fixes. It answers one question: what stops people here, and what should be fixed first.

## Order

1. State the task of the screen, its user and the scope of the review. Read the project's design rules. They override general ones.
2. Look at the running interface at two widths, then do the main task. Then read the code. If there is only code or only a picture, say so.
3. Collect evidence: `path:line`, a size, a measured contrast, a picture. An opinion without evidence is left out.
4. Join symptoms of one cause into one finding.
5. Choose the fix in this order: remove, use the platform, reuse the project's part, correct the value, add something new.
6. Report up to 15 findings, the most serious first. The biggest problem of the whole comes before details, for example a wrong control for the data or no dominant thing.

## Severity

| Level | When |
| --- | --- |
| High | A person cannot finish, loses data, or is misled |
| Medium | It takes effort: hesitation, a mistake that can be repaired, broken look at a common size |
| Low | Finish and consistency |

Always high: a control without a name, no visible focus, a pointer-only action, content cut at 320 px or 200 percent, contrast below the limit for reading, meaning by colour alone, a destructive action without undo or a question, cut text without a way to the full one, hidden content without a sign, an error without a way out, a status colour against its meaning, motion that ignores the reduced setting.

## Domains

Control and data, layout, words, typography, colour, surfaces, motion, states, accessibility, adaptation, performance, worn patterns. Load the guide of a domain when a finding depends on its numbers.

## Report

| Severity | Domain | Where | Now | Better | Why it matters |
| --- | --- | --- | --- | --- | --- |

"Better" is concrete: the value, the component or the words. After the table: what was covered, what was not checked, what works and must stay, and the verdict in one sentence.

## Review of a change

Compare with the merge base. Read the removed lines too: a lost label, focus style, state or translation is a regression. Mark each finding as introduced, regression or already there. The last kind goes to a separate short list.
