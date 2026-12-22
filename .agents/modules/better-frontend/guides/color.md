# Colour

## Build a system

- Existing project: use its tokens and its notation. Add a token when a value is missing. A raw value in a component is a defect.
- New project: `oklch()`. One neutral ramp, one accent ramp, and up to four status ramps (danger, warning, success, information).
- Two layers. Primitives: `--neutral-1` to `--neutral-12`. Semantic: `--color-{bg|text|border}-{role}-{state}`. Components use only semantic tokens.
- A ramp keeps its hue. Chroma is highest in the middle and falls to both ends. Steps near white are small, 0.04 to 0.05 in lightness.
- The neutral has a little of the accent's or the scene's hue, chroma 0.005 to 0.02. Pure grey next to a warm accent looks dirty.
- A status hue is at least 15 degrees away from the accent. If the brand is red, danger gets an icon and words as well.

## Use

- Proportion: about 90 percent neutral, 8 percent support, 2 percent accent in a product. An expressive site may flood a whole view with one colour. Then it is the background and not an accent.
- One filled accent action per view. The rest are neutral, outlined or text.
- Colour marks meaning, state or the main thing. An icon, a tag or a heading does not get colour as a treat.
- The same colour means the same everywhere. Green is not both "success" and "category 2".
- Meaning is never carried by colour alone. Add a word, an icon, a shape or a position.
- Selected, hover and pressed are steps of one ramp, 1 step apart, in the direction of more contrast.
- Text on a coloured surface is a step of the same hue, or black or white with measured contrast. Grey text on colour looks dead.

## Where a palette comes from

For a site, take colour from something real: the product's material, its light, the place, a print technique, a photo in the hero. Choose the dominant colour first, then the paper, then one that argues with them. Purple to blue gradients, cream with a serif and terracotta, black with acid green, and neon on dark are the average of all generated pages. They need a reason from the brief.

## Dark theme

- Dark has its own values. It is not an inversion.
- Background is `oklch(0.14 to 0.2 ...)`, text is about 0.93, never pure white on pure black.
- Higher surfaces are lighter. Shadows almost disappear, so a 1 px light edge does their work.
- Saturated colours lose some chroma and gain lightness.
- Images and logos get checked separately.
- One mechanism for the theme: either `light-dark()` with `color-scheme`, or a class, across the project. `color-scheme` is always set, so native parts follow.
- While the theme switches, transitions are off for one frame.

## Contrast

Measure the pair that is rendered, with opacity and background picture included. The `contrast` tool of this module computes both scales.

| What | WCAG 2 | APCA, absolute Lc |
| --- | --- | --- |
| Reading text | 4.5 | 75 |
| Text from 24 px, or 18.7 px bold | 3 | 60 |
| Icons, borders of inputs, focus ring, chart marks | 3 | 45 |
| Placeholder and hint | 4.5 | 60 |
| Disabled | no minimum | 30, so it can be read |

Text over a photo is checked at its worst place. A local gradient under the text, or a calm area of the picture, is better than a dark film over all of it.

## Gradients and wide gamut

- A gradient belongs to light or material: sky, metal, a lit surface. `linear-gradient(in oklab, ...)` avoids a grey middle. Add a little noise when bands are visible.
- Text stays one colour.
- Display P3 is an improvement inside `@media (color-gamut: p3)` with an sRGB value before it.
- `prefers-contrast: more` strengthens borders and secondary text. In `forced-colors` surfaces keep a transparent border that becomes visible.
