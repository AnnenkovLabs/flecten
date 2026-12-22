# Layout

Structure comes before decoration. When the grouping is right, most borders and cards are unnecessary.

## Order of work

1. List what is on the screen and what people do there, by frequency.
2. Put the most frequent action or the main object in the main place, at the main size.
3. Group by meaning. Then set distances. Then add a surface only where distance is not enough.
4. Read the screen in source order. It equals the visual order and the focus order.

## Grouping

- The gap between groups is at least twice the gap inside a group.
- Spacing scale: 4, 8, 12, 16, 20, 24, 32, 40, 48, 64, 96, 128. Inside small controls also 2, 6, 10, 14.
- 12 px between bordered neighbours, 24 px between borderless ones.
- Separation is added in this order: space, alignment, a hairline, a tinted area, a card. Stop at the first that works.
- One frame per object. A card inside a card, an icon in a tinted square inside a card, and a screenshot in a frame inside a panel lose their outer frame.
- Everything on one axis shares one edge. Fix the container's padding, never one child's margin. Optical exceptions are 1 to 2 px and only for icons and round letters.

## Hierarchy

- One primary action per view. Up to two more stay visible, the rest go into a menu that names them.
- Importance is shown by position and size first, weight second, colour last.
- The label of a value is quieter than the value.
- Details appear where they are needed: next to the item, on demand. The way to them is visible before hover.
- A scrollable area shows a part of the next item, 16 to 32 px, or a fade, so people know there is more.

## Building it

- Grid for two dimensions, flex for one. `gap` for distances. Children have no outer margins.
- `minmax(0, 1fr)` for fluid tracks, `min-width: 0` on shrinking flex children, `flex-shrink: 0` on icons and avatars.
- A component reacts to its container with container queries. The page reacts to the viewport.
- Breakpoints are where the content breaks. Device names are not breakpoints.
- Logical properties: `padding-inline`, `margin-block`, `inset-inline-start`.
- Full height is `100dvh`, or `min-height` so content can grow. Full width is `100%`, since `100vw` adds the scrollbar.
- Sticky header: `scroll-padding-top` equal to its height, so anchors and focus are not covered.
- Reading text has `max-width` of 60 to 75 characters. A page has a maximum width too, and full-bleed areas break out of it on purpose.
- Safe areas: `env(safe-area-inset-*)` for bars on the edge of a phone.
- `z-index` values are named tokens in one list: base, sticky, dropdown, overlay, toast.
- `scrollbar-gutter: stable` where content can start scrolling.

## Density

- Pick the density of the product once: comfortable (rows 44 to 52 px) or compact (rows 28 to 36 px). Compact keeps 13 to 14 px text and the hit area.
- In tools, empty space goes around groups. Inside a working table it costs the user rows.
- On sites, one section has one idea. At 1440 by 900 a visitor sees one section with its point.
- Air of a section on a site, above and below: about 144 px on a desktop, 112 on a tablet, 88 on a phone. From its heading to its content: 56 and 40 px. An empty area higher than a third of the window needs a reason.

## Narrow and short windows

- Check 320, 390, 768, 1024, 1440 and one short window about 640 px high.
- On a phone the order is decided again: object, action, details. Side panels become a sheet or a screen, tables become rows with the two compared values, toolbars keep three actions and a menu.
- The main action stays reachable with the thumb and is not covered by the keyboard.
- Nothing is hidden because it did not fit. It moves to a place with a name.
- Sideways page scroll is a bug at its source. `overflow-x: hidden` on the page only hides it.
