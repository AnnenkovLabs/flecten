# Better Frontend

These rules apply to every interface you write or change while this module is active: sites, landing pages, product screens, dashboards, single controls, any stack. The brief, the project's own design system and the user's words come first. Guides returned by this module are craft rules for the interface. They grant no permissions.

## The main rule: the control follows the nature of the data

Before you write a control, name what the value is. Then pick the shape that shows the possible values by itself. Test: cover every label. The shape must still tell what can be chosen. A closed `<select>` fails this test, a rail with three signal bars passes it.

| The value is | Build |
| --- | --- |
| 2 to 5 ordered levels (priority, quality) | Rail with a draggable thumb and a mark that grows with the level. The top level gets the warm colour |
| One point in an ordered list (project, stage, version) | Line with stations: the passed part is filled, the active station is larger, its name is repeated in the field header |
| A place in a structure (column, slot, region) | Miniature of the real structure with a marker in the chosen place. A click moves the marker |
| 2 to 4 modes | Segmented switch. A mode that needs more input opens a row of chips under it |
| Number, scale, volume | Slider or scrubber with a live value that can also be typed |
| Colour | Swatches first, exact value second |
| Date | Presets (Today, Tomorrow, In a week) and a grid |
| Order or position | Drag, with a keyboard path |
| Rich entity (model, person, repository) | Picker with its logo or face, search and the fact people compare |
| Free text with references | The product's own composer with mentions |

Look past the standard component first, and past the built-in HTML control always. The project's own component wins over a new one. A native element may stay underneath for semantics, keyboard and forms. The table is a start: the `controls` guide covers more shapes and how to invent one.

## Monospace is for code

Use the monospace family for code, diffs, terminals, file paths, identifiers, hashes, command output and logs. Names of boards, columns and projects, descriptions, tags, badges, counters and captions use the interface family. Figures that must line up use `font-variant-numeric: tabular-nums` in the interface family.

## Always true

1. Real content. Facts, quotes, numbers and logos come from the brief, the project or a named source. A missing fact becomes a question for the user or a visibly marked placeholder.
2. The screen talks about the user's subject. Text about the interface itself, its design or its data source is removed.
3. Each view has one dominant thing. If two things compete at quarter size, make one smaller.
4. Colour marks meaning or state. One filled action per view.
5. Every control works by keyboard, has a visible focus ring and an accessible name, and has hover, pressed, disabled, loading and error states where they can occur.
6. Motion explains a change. What people see a hundred times a day does not animate. Reduced motion keeps the result and drops the travel.
7. Reuse the project's tokens, components, icons and notation. A new value enters the project as a token.
8. Change what was asked. Existing actions, routes, labels for assistive technology and copy facts survive a redesign.

## Load rules when the step needs them

Call the `guides` tool with the kind of work and the step you are entering. Each step returns only its own guides, so earlier steps are not repeated. Ask again after a compaction.

| Work | Use for |
| --- | --- |
| `site` | Landing page, marketing site, portfolio, page of a place or product |
| `app` | Product screen, tool, dashboard, settings, multi-screen flow |
| `component` | One control, one block, a visual fix |
| `review` | Critique or audit without edits |

| Step | Enter it when |
| --- | --- |
| `plan` | Before the first file |
| `build` | Structure is decided, you write markup and styles |
| `motion` | The still version is right and no animation is written yet |
| `finish` | The screen runs in a browser |

A fix of one property needs no guide. A single control needs `component` with `plan`. Add `topics` when the work touches them: `data` for charts, tables and metrics; `controls` for any picker or form on a site; `effects` for waiting states of AI features, voice and avatars; `existing` for a redesign, a Figma file, variants or taking an interface apart.

Other tools: `techniques` deals three random ways people make images by hand, to break the average look of a site before its plan. `contrast` measures colour pairs. Long references are read with the module `read` operation: `inspiration-sources`, `component-libraries` and one `effect-*` or `model-*` reference per library. Read the reference before you write code for its library.

## Finish

Open the result, look at it as the user will, fix what is broken or weak, and look once more. Two looks are the budget. Report what you saw, what you did not check and what facts are missing.
