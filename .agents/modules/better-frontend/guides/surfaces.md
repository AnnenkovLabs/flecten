# Surfaces, icons and pictures in the interface

## Corners

- Nested corners share a centre: outer radius = inner radius + padding + border width. This matters while the padding is up to 24 px. With more space the two shapes are independent.
- A project has 3 or 4 radii as tokens: control, card, panel, full. Full rounding is for avatars, switches, chips and a deliberate brand shape.
- An element that touches the edge of the screen or the panel has straight corners there.
- `corner-shape: squircle` is an enhancement on top of `border-radius`.

## Depth

- A project uses one language of depth: hairlines, or shadows, or tints. Mixing all three makes noise.
- Light comes from one side. Higher objects have a larger and softer shadow.
- Card on light, instead of a grey border:

```css
box-shadow:
  0 0 0 1px rgb(0 0 0 / 0.06),
  0 1px 2px -1px rgb(0 0 0 / 0.06),
  0 2px 4px 0 rgb(0 0 0 / 0.04);
border: 1px solid transparent; /* visible in forced colours */
```

- Hover raises the three values to 0.08, 0.08 and 0.06.
- On dark the ring is `0 0 0 1px rgb(255 255 255 / 0.08)`, 0.13 on hover, and the surface is one step lighter.
- Blur behind a surface is for a bar or a sheet over moving content. It needs a solid fallback and enough tint for the text to pass contrast over any content.
- A coloured stripe on one side of a rounded card is reserved for a real alert.

## Alignment by eye

- The side of a button with an icon has 2 px less padding than the side with text.
- A play triangle moves 2 px to the right. Arrows, quotes and round shapes are placed by eye.
- An icon next to text aligns with the capital height of the first line. In a multi-line row it stays at the first line.
- Text in a button is centred by its capital height. See `text-box` in the typography guide.

## Icons

- One family, one size grid (16, 20, 24), one stroke. Stroke follows the text beside it: 1.5 px with weight 400, 2 px with 500 to 600, 2.5 px with 700.
- `currentColor`. Outline by default, filled for the active state.
- An icon is used when it is recognised faster than the word, or when it speeds up scanning of a list. Otherwise the word stands alone. Unusual actions have the word next to the icon.
- An icon stands on the surface itself. The tinted rounded square behind it is removed.
- Directional icons flip in right-to-left languages. Clocks, media controls, checkmarks and logos do not.
- Real brand marks come from `gilbarbara/logos` or Simple Icons, file type icons from an icon set. Emoji are not icons.

## Pictures and faces

- A thin outline keeps a light picture from melting into a light page: `outline: 1px solid rgb(0 0 0 / 0.1); outline-offset: -1px`. On dark use white with the same opacity. The outline is neutral, never a tint of the brand.
- `aspect-ratio` or width and height are always set. `object-fit: cover` with a chosen `object-position`.
- An avatar has a fallback with initials in a stable colour derived from the identity, and never a grey head.
- Stacked avatars have a gap ring in the colour of the background. The last item shows the exact number left.

## Lists and tables as surfaces

- Rows are separated by space or a hairline that starts at the text, and not by cards.
- The hover of a row covers the whole hit area with the same radius rule as other surfaces.
- Actions of a row are visible on touch and on keyboard focus. If they appear on hover, their place is reserved.
