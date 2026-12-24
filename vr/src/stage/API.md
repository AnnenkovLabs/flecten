# Stage API

Code is an ES module with top-level `await`. `THREE`, `scene` and the functions below are globals. No DOM, no network, no timers; `import` only `"three"`.

## Telling

- `await step("Sentence.", ...objects)`: speaks the sentence, shows it in large type, shows the objects under it, clears the earlier step off the table. 1 to 5 steps.
- `await say("Sentence.")`: speaks without showing. At most 200 characters; 60 sentences a play.
- When the last step finishes, its sentence is enlarged as the conclusion.

## Things to show

- `text(string, { size?, color?, width?, weight? })`: `size` is letter height in metres, 0.016 to 0.08, default 0.022; `width` 0.1 to 0.9; `weight` 600 or 800; `color` must be light enough for dark felt (7 to 1), default warm white; 300 characters; `\n` breaks a line.
- `code(string, { language?, highlight?, removed?, added?, width? })`: at most 14 lines, 18 rows after wrapping; marks are 1-based line numbers; `removed` and `added` lines are both part of the string; `width` 0.2 to 0.8; colours for js, ts, jsx, tsx, json.
- `sheet.lift(line)`: returns that line of a code sheet as its own object, rising from the page; the page opens room around it.
- `picture(name, { width?, crop? })`: a picture you were given, by name; `width` 0.1 to 0.8; `crop` is `[left, top, width, height]` as fractions 0 to 1.
- At most 24 texts, sheets, pictures and lifted lines.

## Placing

- Do not set positions: the stage lays everything out. Anything passed to `step` or `scene.add` without a position is laid out.
- Stage space in metres: origin on the table centre, y up, +z towards the person; 1.1 wide, 0.6 high, 0.5 deep.
- Setting `position` places an object by hand (a sheet by its centre); it keeps turning to the person unless you rotate it.

## Time and motion

- `await move(object, { to?, turn?, scale?, hop?, squash? }, seconds)`: `to` is `[x, y, z]`; `turn` is degrees (a number turns around the vertical); `scale` is a number or triple; `hop` is true or a height in metres.
- `await wait(seconds)`, `await all(promise, promise)`.
- `onFrame((seconds, delta) => {})` for continuous motion.
- `object.userData.onSelect = () => {}` runs when the person touches it.

## Meshes

- Three.js `Mesh`, `InstancedMesh`, `Line`, `Points` with built-in materials, no textures or shaders; meshes stand on the table (bottom at y = 0).
- At most 60 drawn objects and 60000 triangles.

## Errors

- The play returns an error text with the line number for code mistakes.
- After the first sentence and at the end the stage reports what is hidden, outside the stage, too small to read, floating, sunk or never shown.
- Top-level code must finish for the play to end.
