# Scenes: scroll, shaders, 3D, signature moments

## What a page needs

- One big moment and up to two small ones, in different thirds of the page, with a plain section between them. A quiet page has only a good entrance.
- A moment shows something about the subject: a change, steps, a route, a comparison, a scale, parts of a whole. If the subject stays the same after it, the moment is decoration.
- Bring real material: at least three related pictures for a photo sequence, a real path with distances for a route, a real interface for a product scene.

| The subject has | Scene |
| --- | --- |
| A before and an after | One frame that changes with scroll, or a divider moved by hand |
| Steps | Fixed frame beside steps, each one changes one detail |
| Parts | The object comes apart and names its parts |
| A path | A line that is drawn while the places pass by |
| Levels of scale | One continuous move from the detail to the whole |
| A process in time | A film whose frames follow the scroll |
| A material | A shader of this material that reacts to the pointer |
| A strong sentence | Words that light up as they are read, once per site |

## Entrance

The first view is built in 1.1 to 1.5 seconds with an order: ground, main thing, headline, action. The headline is readable from the first frame and the action works at once. It plays once per visit. No loading screen.

## Scroll

- The browser's own scroll. A smooth scroll library only when the art direction rests on it, and never in an app.
- Position is read by `animation-timeline: view()`, ScrollTrigger or one observer. No heavy work in a scroll listener.
- A held stage lasts 1 to 3 screens: one for a single gesture, at most one per chapter with its own picture. Something changes all the time. A stage that has stopped looks broken.
- The first and the last 3 percent of the hold are still, so nothing jumps when it takes and releases.
- It works backwards and when a person stops in the middle: every frame is a finished composition with legible words.
- Between two steps the old one leaves before the next one enters. Two half-visible texts never stand together, and neither does an empty stage.
- One step carries up to 25 words. One element has one movement: either an entrance or a link to the scroll.
- What people read or buy appears within a quarter of a screen and 300 ms.
- Anchors, search in the page and the keyboard lead to the right place.
- On a phone most held scenes become an ordinary sequence: picture, text, picture, text.

## Shaders and WebGL

- A shader is material, light or matter: water, paper, metal, dust, heat, print dots. A slow colour cloud can be CSS and is usually unnecessary.
- Start from a strong ready one (`component-libraries`), change colours, scale, speed and grain to the direction, or write your own.
- Up to 4 live contexts on a page, better one. Pixel ratio up to 1.5, about 1.5 megapixels, noise and particles at half resolution.
- Time is measured in seconds and not in frames. Outside the view and in a hidden tab the loop stops.
- A poster stands first. It stays without WebGL, under reduced motion and on a weak device. If the shader fails to compile, the page looks finished.
- Text above it keeps its contrast on the lightest and the darkest frame.
- Compilation happens before the moment when it is needed.
- A still ground is rendered once and kept as a picture.

## 3D

- It is worth it when the object is turned, taken apart or changes material. Otherwise a rendered picture is better and lighter.
- Light first: one key, a soft fill, an environment map. Then material, then geometry. Contact shadows put the object on the ground.
- A model is up to 2 MB compressed (Draco or Meshopt, KTX2), loaded after the first paint, behind a poster.
- Dragging has inertia and limits, and does not take vertical scroll on touch. Keyboard arrows turn it too.

## Pointer

A custom cursor only in one area where it carries a function, such as "drag" on a gallery. The system one stays elsewhere. Magnetic and following effects use the time formula from the `motion` guide and exist only for a fine pointer.

## Construction

Animate `transform`, `opacity`, `clip-path` and uniforms. One library for motion on the page. Clean up on unmount: loops, observers, contexts, listeners. Without scripts and under reduced motion the whole content stands in the normal flow. Test at 60 frames per second on a middle phone and with the processor slowed four times: frames over 50 ms are found and removed.
