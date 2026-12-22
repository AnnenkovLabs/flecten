## Wake
- Reason: merge conflict
- From: {{from}}
- Trust: {{trust}}
- Time: {{time}}

### Details
A pull request of the person no longer merges cleanly. The runtime already prepared the merge outside the person's checkout:

{{state}}

If a task is resolving it, wait for it. When it finishes, read its diff. Then:
- if the two sides ask for genuinely different behaviour, do not choose between them: ask the person first and push only after the answer;
- otherwise `github` `push` the sandbox to the branch of the pull request. The runtime makes the merge commit and never forces.

When it is settled, tell the person in one message what clashed and how it was resolved.

{{body}}
