# Motion

Motion answers one of three questions: where did this come from, what changed, did it hear me. If it answers none, the change is instant.

## Should it move

| How often a person sees it | Motion |
| --- | --- |
| Over a hundred times a day: typing, keyboard navigation, command palette, tab switch | None |
| Tens of times: hover, menu, toggle | Under 200 ms, small distance |
| Sometimes: dialog, sheet, toast, drag and drop | Full transition |
| Rarely: first run, success of a long job, opening of a site | May be a moment of delight |

## Times and curves

| Element | Enter | Exit |
| --- | --- | --- |
| Press | scale 0.96 to 0.98, 150 ms | 150 ms |
| Hover colour | 120 ms | 150 ms |
| Tooltip | 150 ms after a delay of 300 to 500 ms, the next one in the group has no delay | 100 ms |
| Menu, popover, select | 200 to 250 ms from scale 0.96 | 150 ms |
| Dialog | 250 to 350 ms from scale 0.98 | 200 ms |
| Sheet, side panel | 350 to 450 ms | 250 ms |
| Icon swap | scale from 0.25, blur 4 px, opacity, 300 ms | same time, crossing |
| Group of items | 300 ms each, 12 px, blur 4 px, 40 to 100 ms between, whole group under 600 ms | 150 ms together, 12 px |

- Entering and reacting use a curve that starts fast: `cubic-bezier(0.2, 0, 0, 1)`. Movement across the screen uses `cubic-bezier(0.65, 0, 0.35, 1)`. Constant movement is linear. An `ease-in` start feels late in an interface.
- Springs: bounce 0 and duration 0.3 to 0.45 s for the interface. Bounce up to 0.2 after a throw or a drag, where the hand gave the energy.
- Press scale is one value for the project, 0.96 by default. Large surfaces use 0.98 or only colour.
- Exit is quieter and shorter than enter.

## Rules of construction

- State changes use transitions, so a reversed action turns back from the current position. Keyframes are for sequences that run once or loop.
- Name the properties: `transition: opacity 150ms, transform 150ms`. Animate `transform`, `opacity`, `filter`, `clip-path`. Height goes through `grid-template-rows`, `interpolate-size` or a measured value.
- A popup grows from its trigger: `transform-origin` is set by the position. A dialog grows from the centre.
- What changes place moves there and does not vanish and reappear: `layoutId`, View Transitions or FLIP. One shared element has one identity on screen at a time.
- Exit of removed nodes needs the framework's support: `AnimatePresence` (`popLayout` for lists, `wait` for one slot), Svelte transitions, `@starting-style` with `transition-behavior: allow-discrete`.
- The first render of a page does not play state transitions (`initial={false}`).
- `will-change` appears after you have seen a jump, on that element only.
- Interaction never waits for motion. A click during an animation is accepted.

## Under the finger

- During a drag the object is under the finger exactly, with no transition. It starts after 3 to 6 px.
- Release uses velocity. A throw passes the threshold by speed, about 0.11 px per ms, or by half of the distance.
- Past the limit there is resistance: `offset * 0.55 / (1 + offset * 0.55 / size)`. It returns with a spring.
- A follower that chases a pointer uses time, not frames: `x += (target - x) * (1 - Math.exp(-lambda * dt))`, lambda 3 to 8 for soft and 12 to 20 for tight.

## Reduced motion

`prefers-reduced-motion: reduce` keeps the result and the feedback. Travel, scale, parallax and loops become an opacity change up to 150 ms or nothing. Autoplay stops. The check covers JavaScript animation too, and it reacts to a change of the setting.

## Look at it

- Play it at 10 percent speed. Frames that show two overlapping texts, an empty box or a jump in size are defects.
- Interrupt it in the middle and reverse it. Trigger it ten times fast.
- Two parts of one transition start together or with a chosen order. Accidental offsets of 30 ms look like a bug.
- If you removed it and nothing became harder to understand or less pleasant, leave it out.
