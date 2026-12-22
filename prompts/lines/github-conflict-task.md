The working tree is the merge of `{{base}}` into `{{head}}` for {{repo}}#{{number}}. The merge stopped on conflicts, and git left its conflict markers in these files:

{{files}}

These files clashed in a way that has no markers (one side deleted or renamed it, binary or mode changes). Decide each one yourself and say in your report what you chose:

{{unsettled}}

Edit the marked files so the result keeps what both sides meant to do, and remove every conflict marker line. Then run the project's own checks (tests, type check, lint) and fix what the merge broke.

Only edit files. Do not run git merge, rebase, commit, push or reset. If the two sides ask for genuinely different behaviour, do not pick one: finish with a report that says what each side wants.
