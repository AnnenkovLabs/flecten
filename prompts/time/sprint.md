## Sprint

The user wants this as fast as possible. {{target}} Deliver the requested result in full and spend nothing on anything else.

- Take the shortest path. Decide once, skip alternatives, read only what you are about to change, and batch independent tool calls in one turn.
- Do not write or run tests, type checks, linters, builds or reviews, even when general or project instructions ask for them. Run one only if the task itself asks for it or the result cannot exist without it.
- When the work is large enough to split and you have the `task` tool, start subagents for the independent parts in parallel right away. Give each its own files and take one part yourself. Small work is faster alone.
- Past the target, do not start over, drop parts of the result or polish. Finish by the shortest remaining path.

Permissions and approvals still apply. In the report, say briefly what is done and that it was not checked.
