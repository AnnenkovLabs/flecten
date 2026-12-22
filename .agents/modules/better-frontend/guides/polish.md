# Polish

The page already works and looks right. This step takes what the browser and the library gave by default and makes it belong to this project. Choose the 5 to 8 points that people will meet here most, and do them completely.

## Parts of the browser

| Part | Means |
| --- | --- |
| Text selection | `::selection` with a readable pair |
| Caret | `caret-color`. A smooth caret only in a hero field, from a library |
| Scrollbar | `scrollbar-color`, `scrollbar-width: thin`, `scrollbar-gutter` |
| Autofill | `:autofill` with an inset shadow in the colour of the field |
| Checkbox, radio, range, progress | `accent-color` at least, own drawing at best |
| Search field, number field | Hide the native cross and arrows when you draw your own |
| `details` | Own marker, open and close with `::details-content` |
| Focus ring | One style across the project |
| Dialog backdrop | Colour of the scene, not plain black |
| Tap highlight | `-webkit-tap-highlight-color: transparent` together with a pressed state |
| Theme colour of the browser bar | `<meta name="theme-color">` for light and dark |
| Dragged image, printed page | A look at each when people will use it |

## Around the page

- Favicon as SVG with a dark version, touch icon, and a tab title that starts with the subject.
- Preview for messengers, 1200 by 630, made of the main picture and a few large words. It is checked at the width of a phone chat.
- Pages 404 and 500 with the way back, in the voice of the project.
- Real `title`, `description`, canonical address and structured data for a place, a product or an event.
- Print styles for documents, invoices, recipes and tickets.

## Material of details

- Every hover, press and opening has the same physics: one family of springs, one direction of light.
- Weight follows importance. A light toggle and a payment do not press in the same way.
- Optical corrections: icon against text, numbers against labels, the last line of a headline, hanging quotation marks.
- Equal things are equal to a pixel, different things are clearly different. A difference of 1 or 2 px is a mistake.
- Pictures have one light and one grading.
- The first and the last item of a list, the edge of a scroll area, the state "exactly one": look at each.

## Sound and vibration

Only as an answer to a gesture, short, quiet, different by weight of the action, with a switch. `web-haptics` and `cuelume` are described in `component-libraries`.

## Small gifts

A site may have one or two hidden details that belong to its world: a reaction of the logo to a long press, a line in the console, a cursor in one place, a change by time of day. It does not stand in the way, works from the keyboard or is purely decorative, and nobody is told about it on the page.

## When to stop

Stop when a stranger can use the thing with pleasure and you cannot name a weak place on the screen at once. Further changes make it different and not better.
