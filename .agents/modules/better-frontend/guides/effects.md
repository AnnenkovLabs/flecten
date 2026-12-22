# Effects for waiting, voice, agents and generated media

Ready libraries and when they fit. Read the matching reference with the module `read` operation before you write code. Props differ and must not be guessed.

## Choose by the situation

| Situation | Library | Reference |
| --- | --- | --- |
| Wait under 2 s | None | |
| AI thinks, searches, writes for 2 s and longer | Thinking orbs beside a text label | `effect-thinking-orbs` |
| The same for over 3 s, on the element that does the work | also Border beam, `active` from the real loading flag | `effect-border-beam` |
| A field that loads after submit | Border beam `line` until the results arrive | `effect-border-beam` |
| Prompt field or main button to point at | Border beam `pulse-outside` for the field, `pulse-inner` for the button | `effect-border-beam` |
| Dictation, microphone in a field | Voice glow | `effect-voice-glow` |
| Voice screen that needs a centre | Voice ring | `effect-voice-ring` |
| A confirmation turns into its result, an avatar opens into a card | Distortion waves | `effect-distortion-waves` |
| Face of a bot or an agent | Bot avatars, state from the real status | `effect-bot-avatars` |
| Picture that is being generated or uploaded | Image effects | `effect-img-fx` |
| Shapes that merge and split | Gooey | `effect-liquid-gooey` |
| One badge, upgrade button or large headline that must look precious | Liquid metal, one preset per page | `effect-metal-fx` |
| Interface answers to frustration, side of a voice, a real magnet | On-device models | `model-mood-recognition`, `model-voice-position`, `model-magnetic-ui` |

## Rules

- An effect reports a real state. It starts and stops with that state. Without a state it is decoration and has to earn its place like any picture.
- One effect per area. Never two on one element or on neighbours.
- Between two that fit, take the lighter one. Orbs and beams are light. Voice, avatars and gooey are moderate. Metal, images and waves use WebGL.
- The effect matches the theme and radius of its element and has an explicit size.
- Text says the same as the effect: "Searching 12 files". The effect is hidden from assistive technology and the status is in a live region.
- It pauses off screen, in a hidden tab and under reduced motion.
- In a stack without React look first at whether the library has a build for it. Otherwise build the simplest version by its description: a conic gradient on a masked border, a canvas with dots.
- Before installing a package name it to the user and wait for consent, unless they asked for it. The kits of the models are downloaded by the user under their own licence, which is separate from the code.
- Defaults of a popular library are recognised at once. Set the colour, speed and size of the project.

More components, shaders and motion tools are in `component-libraries`. Its commands have a date. If one fails, open the page.
