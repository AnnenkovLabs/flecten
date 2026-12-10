# Lens: intent

Check the change against what was asked for. The request, plan, task, or session goal you were given is the specification. Read it as a description of the outcome a reasonable person expects, not as a list of loopholes: what the request obviously implies is a requirement even when it is not spelled out.

Trace:

- List the requirements, stated and clearly implied. For each one find the code that delivers it and mark it done, partial, not done, or changed. A touched file is not proof that the requirement shipped: read the behavior.
- Implemented but wrong: the feature exists and does something other than what was asked, or works only for the easy case.
- Reverse check: observable behavior the change adds, removes, or alters that nobody asked for.
- Claims in commit messages, summaries, and session reports are unverified. Check them in the code. A stated rationale never lowers severity.
- Product logic: walk the user-visible flow end to end in the order a user meets it. Steps in the wrong order, a state the user cannot leave, a promise the interface makes that the code does not keep.

Quote the line of the request each finding is about. Missing or wrong required behavior is high severity. Unrequested behavior is medium unless it does harm.

When no request, plan, or goal is available, say so in `notes` and report only contradictions between the code and its own names, comments, and documentation.
