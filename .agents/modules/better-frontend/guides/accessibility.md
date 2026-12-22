# Accessibility and forms

## The base

- Native semantics first: `button` acts, `a href` goes, `label` names, `dialog` interrupts, lists are lists, tables are tables, headings go in order.
- A custom control repeats the keyboard and roles of the matching ARIA Authoring Practices pattern in full. Half a pattern is worse than none.
- Name = the visible text. An icon button has `aria-label` with the action. The accessible name starts with the visible words, so voice control works.
- State is exposed: `aria-expanded`, `aria-pressed`, `aria-selected`, `aria-current`, `aria-busy`.
- Pictures: informative ones say what they mean, decorative ones have `alt=""`, a picture in a link says where the link goes, charts have a short conclusion and a table.
- `lang` on the document and on fragments in other languages.

## Keyboard and focus

- Tab moves between controls, arrows move inside a composite control, Escape closes the top layer, Enter and Space act.
- Ring: `:focus-visible { outline: 2px solid var(--color-focus); outline-offset: 2px; }`, contrast 3 to 1 with both neighbours. Nothing clips it and no sticky bar covers it.
- A dialog opens with `showModal()`, takes focus on its first useful element or its heading, and returns it to the trigger. The background is inert.
- After removal of an item focus goes to the next one. After a route change it goes to the new heading.
- A page with navigation starts with a skip link.
- Shortcuts are shown in the menu item or tooltip, can be turned off when they are single letters, and never take the browser's or the reader's own.

## Pointer and touch

- Target: 24 by 24 px is the floor, 40 by 40 is the aim for desktop, 44 by 44 with 8 px between them for touch. A pseudo-element extends a small one. Extended areas do not overlap.
- Everything done by dragging can be done by a click or keys.
- Action happens on release, so a person can slide off.
- Content that appears on hover also appears on focus, can be hovered itself, and closes with Escape.

## Perception

- Zoom to 200 percent and a width of 320 px keep all content and functions.
- Content that moves by itself for over 5 seconds can be paused. Nothing flashes over 3 times a second.
- A live region exists in the page before its text arrives. `polite` for results, `assertive` only for errors that block. Streams announce the finished message, not every word.
- Sound and vibration answer a gesture and duplicate something visible.

## Forms

- Every field has a visible label above it. A placeholder is an example, not a label.
- One column, in the order people know the answers. Related short fields share a row.
- Ask for what is needed now. Mark the smaller group: optional ones, usually.
- `type`, `inputmode`, `autocomplete`, `enterkeyhint` and `name` are right, so keyboards, password managers and autofill work. Paste is always allowed.
- Accept what people type: spaces in a card number, a phone with brackets, a comma in a sum. Format it after.
- Check on submit. After the first error a field is checked while it is being corrected. Checking an unfinished field while someone types is noise.
- An error stands at its field, says what to do, and is tied to it: `aria-invalid="true"` and `aria-describedby`. Focus goes to the first one. A long form has a summary with links.
- The submit button stays active and explains what is missing. If it has to be disabled, the reason is next to it.
- Requirements, limits and formats are visible before the mistake.
- Enter sends a one-field form. In a multi-line field Enter follows the product's rule and the rule is visible.
- Leaving with unsaved work keeps a draft or asks.
- Destructive actions stand apart from the main one.
