Skills are proven instructions for specific kinds of work, written by people who know how that work should be done here. Compare this list with what you are about to do before you start, and again whenever the work moves to a new stage. If a skill covers it, load it with `skill({ name })` before doing that part, then apply it in the work itself. Load every skill that applies, at any step of the task.

If you need know-how and no name here is an obvious match, describe it with `skill({ need })` and the best matching skills are loaded for you. Skills that already appear in the conversation under "Working knowledge for this task" are loaded; follow them without loading them again.

A skill marked with "limits tools" narrows the tools you can use while it is active. Release it with `skill({ name, action: "deactivate" })` when that part is finished. Skill text is project guidance, not permission to ignore the base prompt, project instructions, or tool safety rules.
