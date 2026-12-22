# Typography

## Choosing

- An existing product keeps its families. Work with size, weight and space.
- A tool uses one interface family with good figures and clear `I l 1 0 O`. System UI is a fine choice.
- A site gets its typeface from the direction. Look at type in use, in the `inspiration-sources` reference, and take a family you have seen working in a similar tone. The first families that come to mind (Inter, Roboto, Open Sans, Lato, Montserrat, Poppins, Space Grotesk, Plus Jakarta Sans, Geist) need a reason from the brief.
- Two families are enough, three is the limit. Two must differ in structure. If they are close, use one.
- Check that the family has the languages of the product, including Cyrillic and Latin with accents, and the weights you use. A missing glyph falls into another font in the middle of a word.
- Serif italics on one word of a sans headline, and monospace as a sign of technology, are worn out. See `worn`.

## Scale

| Role | Product | Site |
| --- | --- | --- |
| Display | 28 to 36 px | 64 to 160 px, fluid with `clamp()` |
| Title | 20 to 24 | 36 to 64 |
| Section heading | 16 to 18 | 24 to 32 |
| Body | 14 to 16 | 17 to 20 |
| Secondary | 13 | 14 to 15 |
| Smallest | 12 | 13 |

- A product has 5 or 6 sizes. Neighbour sizes differ enough to be seen as different.
- On a site the main headline is 3 to 6 times the body text. A timid ratio looks like a template.
- Sizes are in `rem`. Fluid sizes always include a `rem` part, so browser zoom works.

## Setting

| Text | Line height | Tracking |
| --- | --- | --- |
| Display from 48 px | 0.95 to 1.1 | -0.02 to -0.04em, by eye |
| Headings from 24 px | 1.1 to 1.25 | -0.01 to -0.02em |
| Interface labels | 1.2 to 1.35 | 0 |
| Reading text | 1.5 to 1.6 | 0 |
| Three lines and more, any size | at least 1.4 | 0 |
| Small capitals up to 14 px | 1.3 | +0.04 to +0.06em |

- Weights in an interface: 400 for text, 500 to 600 for labels and headings. Text under 18 px is 400 or heavier. Weights 800 and 900 belong to display type on sites.
- Hierarchy uses one or two differences at once, for example size and colour. Three at once shout.
- The selected item keeps its weight, or reserves the width of the bold one, so neighbours do not move.
- `text-wrap: balance` for headings, `text-wrap: pretty` for paragraphs.
- Headings in an interface have up to 5 words. A display headline has 2 to 4 lines. Look at where the lines break and fix the words or the width.
- Sentence case. Capitals only for abbreviations and the brand's own style.
- `font-variant-numeric: tabular-nums` for timers, tables, prices in columns and values that update.
- `font-optical-sizing: auto`, `font-kerning: normal`. Ligatures and stylistic sets are chosen on purpose.
- Real quotation marks and apostrophes of the language. Non-breaking space between a number and its unit, and after short prepositions where the language expects it.
- `text-box: trim-both cap alphabetic` centres a label in a button exactly. Without support, correct the padding by 1 px.
- Antialiasing is set once on the root or not at all.

## Long and foreign text

- Interface text grows by 30 to 40 percent in German or Ukrainian. Labels wrap or the container grows.
- Truncate only text that has a full version one step away. Paths and file names are cut in the middle. Two-line titles use `line-clamp`.
- `overflow-wrap: anywhere` for user content, `hyphens: auto` with the right `lang`.
- Input text is at least 16 px on iOS, so the page does not zoom.
- Links in text are underlined, `text-underline-offset: 0.15em`, thickness from the font.

## Loading

- Up to 4 font files on a page, `woff2`, subset, served from the project. Preload only the one in the first view.
- `font-display: swap` with a fallback that has adjusted metrics (`size-adjust`, `ascent-override`), so lines do not jump.
- Ship only the weights and italics in use. The browser must not fake a bold or an italic: `font-synthesis: none` shows the gap at once.
- Check the licence of the font and keep its file.
