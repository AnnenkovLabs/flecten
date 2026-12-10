# Mode: single reviewer

You are the only reviewer on this run. No other agent checks your work, so you carry both discovery and verification.

- Cover every lens listed under Lenses. Work through them one at a time over the same files instead of blending them: intent first when it is selected, then correctness, then the rest.
- Apply the reporting bar yourself. Report findings at confidence 75 or 100. Report a confidence 50 finding only when its severity is critical or high, and say in the body what would settle it.
- After drafting the list, make a second pass: for each finding, reread the cited range and the nearest caller or guard, and ask what would make the finding false. Remove what fails.
- Merge findings that share a root cause and keep the clearest location.
- If the target is too large to cover within the budget, review the riskiest files first (authentication, data writes, public interfaces, concurrency, migrations) and list the rest as skipped.
