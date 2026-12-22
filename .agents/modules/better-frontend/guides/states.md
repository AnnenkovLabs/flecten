# States and feedback

A screen is all its states. Draw them with real-shaped data before polish.

## List of states

For every view with data: first run, loading, empty, one item, typical, too many, partial failure, failure, no access, offline, updating while visible, finished. For every control: rest, hover, focus, pressed, selected, disabled, loading, success, error. Skip what cannot happen here, and know why it cannot.

## Response

- Something changes within 100 ms of an action, at the place of the action.
- The interface acts first when the action almost always succeeds and can be reversed. On failure it returns the old state, says so in place, and keeps what the user typed.
- Undo is better than a question before. A question is for actions that cannot be reversed, and it names the object and the result: "Delete 12 invoices".
- A result is shown where it happened. A toast is for something that finished elsewhere. It never holds the only copy of an error or the only way to act.
- Success of a common action is the new state itself. No message is needed.

## Waiting

| Expected wait | Show |
| --- | --- |
| Under 300 ms | Nothing extra |
| 300 ms to 2 s | The pressed control shows progress and keeps its size |
| 2 to 10 s, unknown length | What is happening now, in words |
| Over 10 s | Real progress, what is done, Cancel, and permission to leave |

- An indicator that appeared stays at least 400 ms, so it does not flash.
- A skeleton has the shape of the content that comes: same rows, heights and columns. For an unknown shape use a quiet line of text.
- Data that is already here stays visible during an update and is marked as updating.
- Streaming text has a reserved area, follows the end only while the user is at the end, and offers a way back down.
- AI features: see the `effects` topic for waiting indicators, and show real steps instead of invented ones.

## Nothing jumps

- Labels that swap in a button lie in one grid cell, so the widest sets the width:

```css
.swap { display: grid; }
.swap > * { grid-area: 1 / 1; }
.swap > [aria-hidden="true"] { visibility: hidden; }
```

- Timers and counters reserve the widest value and use tabular figures.
- Room for an error under a field is reserved, or its appearance pushes content only below the form's focus.
- Pictures, embeds and ads have their size before they load. Cumulative layout shift stays under 0.1.

## Small mechanics

- Copy: the icon changes to a checkmark after the clipboard write resolved, and returns after 1.5 to 2 s. A second click restarts the timer.
- Hover styles live in `@media (hover: hover) and (pointer: fine)`. On touch there is a pressed state.
- Tooltips of one toolbar share a delay group. A tooltip never holds information that is needed to act.
- Submenus tolerate a diagonal pointer path.
- Decorative layers have `pointer-events: none`. Hidden panels leave the tab order through `inert` or `hidden`.
- `overscroll-behavior: contain` in panels that scroll above a page.
- Double submit is prevented by state and not by a timeout.
- Filters, tabs, sorting and an opened item live in the URL, so reload and Back work. Scroll position returns with Back.
- Drafts survive a reload.

## Empty

- First run explains what will live here in one line and offers the action that fills it. A sample or a template is even better.
- Empty after a filter names the filter and offers to clear it.
- Empty because all is done says that, quietly.

## Stress it

Real life data is part of the build: a name of 60 characters and a name of 1, a word without spaces, 0, 1, 7, 1000 items, 0 and 1 234 567.89, a negative value, a missing picture, a missing optional field, a right-to-left name, emoji, text in German, an old date, two similar names. The container is 320 px. The font is 200 percent.

A development-only switch such as `?state=empty` makes each state easy to see. It is removed from production or lives in the project's story tool.
