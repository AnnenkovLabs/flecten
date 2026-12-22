# Component and asset libraries

Commands were verified on 2026-12-05. If one fails, open the page and take the current command.

## Base components

Most components install with one command from a shadcn registry. Strip away generic default styling and extra frames (`box-in-a-box`). Keep the behavior and restyle it to fit your art direction.

- **shadcn/ui** (https://ui.shadcn.com): A foundation and an entry point to all registries. One CLI searches, previews, and installs components from any library with a registry. Get: `npx shadcn@latest init`, then `npx shadcn@latest search @<registry> -q "<word>"`, `npx shadcn@latest view @<registry>/<name>`, and `npx shadcn@latest add @<registry>/<name>`. Add the registry in `components.json`: `"registries": {"@react-bits": "https://reactbits.dev/r/{name}.json"}`. Agent: MCP: `npx shadcn@latest mcp init --client claude` (or `cursor`, `vscode`). For manual setup, use `npx` with the arguments `shadcn@latest mcp`. Skill: `npx skills add shadcn/ui`. License: MIT. Note: shadcn itself is a bare, utilitarian foundation. Its defaults give you a generic SaaS template (blanding). Remove the frames and rebuild it in your style.
- **React Bits** (https://reactbits.dev): 200+ components for text reveals and breakups, WebGL backgrounds, cursors, galleries, and menus. Microinteractions have their own section at reactbits.dev/c/micro. Get: `npx shadcn@latest add @react-bits/<Name>-TS-TW` (`JS`/`TS` and `CSS`/`TW` variants). Without shadcn: `npx jsrepo@latest add https://reactbits.dev/r/<Name>-JS-CSS`. License: MIT + Commons Clause. Free for your own and client sites. Resale of the components is prohibited.
- **Canvas UI** (https://canvasui.dev): Real HTML rendered in a canvas with shader effects such as liquid, glass, and distortion. Text stays selectable and readable. Get: `npx shadcn@latest add @canvas-ui/<name>-react` (also `solid`, `preact`, `vue`, `svelte`, `vanilla`). The `-webgpu` suffix gives you a WebGPU build. Note: HTML in canvas works in Chrome 157+. Other browsers show regular HTML. Plan the fallback upfront.
- **Paper Shaders** (https://shaders.paper.design): Ready-to-use shaders with zero dependencies: mesh and grainy gradients, dithering, halftones, ribbed glass, water, liquid metal, paper texture, and image dithering. Get: `npm i @paper-design/shaders-react`. For plain JS, use `@paper-design/shaders`. Pin the 0.0.x version because parameters change. License: Apache-2.0.
- **ThreeUI** (https://threeui.com): three.js hero sections and backgrounds, plus shader effects for interfaces. Get: Code on each component page. Some components are on 21st.dev.
- **Libraries.dev** (https://libraries.dev): Small, carefully tuned packages by Jakub Antalik for border beams, thinking orbs, bot avatars, gooey liquid, metal, image effects, voice glow, and distortion waves. Get: npm packages `border-beam`, `thinking-orbs`, `bot-avatars`, `liquid-gooey`, `metal-fx`, `img-fx`, `voice-glow`, `voice-ring`, `distortion-waves`. License: MIT. Note: React 18+.
- **Magic UI** (https://magicui.design): Animated landing-page blocks, including marquees, a globe, beams, lists, and illuminated grids. Get: `npx shadcn@latest add @magicui/<name>`. Agent: MCP: `npx -y @magicuidesign/mcp@latest`. License: MIT. Note: The most popular blocks are on every other landing page. Pick less common ones or restyle them beyond recognition.
- **Aceternity UI** (https://ui.aceternity.com): Large, striking blocks with 3D cards, beams, parallax, and perspective marquees. Get: Registry `"@aceternity": "https://ui.aceternity.com/registry/{name}.json"`, then `npx shadcn@latest add @aceternity/<name>`. Note: The blocks are recognizable. Restyle them or the site will look like Aceternity.
- **Motion Primitives** (https://motion-primitives.com): Motion building blocks for text effects, morphing, transitions, and progressive blur. Get: `npx motion-primitives@latest add <name>`. License: MIT.
- **Animate UI** (https://animate-ui.com): Animates shadcn components already in your project, plus animated icons and backgrounds. Get: `npm install @animate-ui/react motion`, then `npx @animate-ui/cli@latest animate all`.
- **UICapsule** (https://www.uicapsule.com): Catalog with style filters for minimal, geometric, skeuomorphic, pixel art, colorful, cyberpunk, and playful designs. Get: `npx shadcn@latest add https://www.uicapsule.com/r/<name>.json`. Site filter: `?element=controls&style=skeuomorphism`. Agent: Entire catalog as text at https://www.uicapsule.com/llms.txt. License: MIT.
- **Cult UI** (https://www.cult-ui.com): shadcn-based components with distinctive textures, shadows, and expandable panels. Get: Command on each component page.
- **Fancy Components** (https://www.fancycomponents.dev): Playful text and cursor effects, including letters with physics, interactive variable fonts, trails, and stretchy elements. Get: Command on each component page.
- **Skiper UI** (https://skiper-ui.com): Uncommon shadcn-based components for choreographed scrolling and image reveals. Get: Command on each component page.
- **useLayouts** (https://uselayouts.com): Animated layouts and small interactions built with Motion. Get: Command on each component page.
- **Motion Garden** (https://motion-garden.vercel.app): 154 small animated components. License: MIT.
- **Number Flow** (https://number-flow.barvian.me): Numbers animate one digit at a time. Get: `npm i @number-flow/react`. License: MIT.
- **Torph** (https://torph.lochie.me): Text morphing that turns one word into another letter by letter. Get: `npm i torph`. License: MIT.
- **Sonner** (https://sonner.emilkowal.ski): Toast notifications with correct physics and swipe to dismiss. Get: `npm i sonner`. License: MIT.
- **Vaul** (https://vaul.emilkowal.ski): A mobile bottom sheet you can drag with a finger. Get: `npm i vaul`. License: MIT.
- **cmdk** (https://cmdk.paco.me): A command palette. Get: `npm i cmdk`. License: MIT.
- **ElevenLabs UI** (https://ui.elevenlabs.io): Voice and audio components, including orbs, waveforms, players, and dialogue blocks. Get: Command on each component page.

## Signature controls

Open the demos, try them, and check how they move between states. Record the creator of each distinctive component.

- **Uiverse** (https://uiverse.io): Thousands of community elements in plain CSS and Tailwind: buttons, switches, checkboxes, loaders, inputs, and cards. Includes metal levers and buttons that turn into parcels. Get: Browse by purpose and sort by favorites: `https://uiverse.io/switches?orderBy=favorites` (also `buttons`, `checkboxes`, `cards`, `loaders`, `inputs`, `radio-buttons`, `forms`, `patterns`, `tooltips`). Browse by material at `https://uiverse.io/tags/metallic`, `/tags/3d`, `/tags/skeuomorphism`, or `/tags/realistic`. Code is on each element's page. Agent: The `uiverse-io/galaxy` repository holds the whole archive in `Buttons`, `Cards`, `Checkboxes`, `Forms`, `Inputs`, `Notifications`, `Patterns`, `Radio-buttons`, `Toggle-switches`, `Tooltips`, and `loaders`. Files named `<author>_<title>.html` contain both markup and styles. License: MIT.
- **21st.dev** (https://21st.dev): 12 000+ community components in React and Tailwind, each with a live preview. Get: `npx shadcn@latest add "https://21st.dev/r/<author>/<component>?api_key=$API_KEY_21ST"`. Agent: `npx @21st-dev/cli@latest init --client claude` (or `cursor`, `codex`, `vscode`, `devin`). MCP at `https://21st.dev/api/mcp` with the `x-api-key` header: `search` (free), `get_component`, `get_inspiration`, `search_logo`. Append `.md` to read pages as text: `https://21st.dev/community/components/s/skeuomorphic.md`. Note: The free tier gives you two code pulls per day. Spend them on immediately visible elements. Skip `generate` so you get a component made by a person.
- **Animorio** (https://animorio.com/en/animations/): About 2 400 animations and components in GSAP, CSS, and WebGL, including a brass toggle, a box-shaped button, and switches that look like real objects. Get: Code and archive on the page, with React and Vue tabs. License: Free for your own and client sites. Resale is prohibited.
- **woooms** (https://woooms.com): WebGL materials make ordinary buttons look like chrome, a coin, or a key. Its “moments” send a button flying like a paper plane, crumple it, burn it, or shred it. Get: `npm i woooms`. License: MIT. Note: Mouse only. Add your own feedback on phones.
- **We.Inc** (https://we.inc/components): Hundreds of components in React, Tailwind, and plain HTML. Photorealistic controls include a brass switch, a WebGL enamel lever, and a resin key. Get: Code on each component page.
- **The Wonder Cabinet** (https://thewondercabinet.dev): 100 components, each with its own visual style in a single HTML file. License: MIT.
- **Forever** (https://forevercomponents.com): Buttons and switches in single HTML files, including a mercury switch, ferrofluid, an elevator button, and a wax seal.
- **Bevel** (https://bevel-ui.vercel.app): 50 shadcn and Base UI components with a metal feel, including a lever and a guarded switch. Themes include brass, Bakelite, and anodized metal.
- **Tactile UI** (https://tactileui.dev): Braun-style knobs, dials, and keys. License: Paid ($99), with six components under MIT.
- **Nexus UI** (https://nexus-ui.com): A mercury switch and a slingshot send interaction. License: Mostly paid.
- **AIMRAN Library** (https://library.aimran.es): 1 000+ free animated components in HTML, CSS, and React, with many microinteractions.
- **movin.design** (https://movin.design): Interactions based on physical objects, including a parcel card and a cargo dispatch button.
- **ns-ui** (https://design.helpmarq.com): 542 interaction components with a shadcn registry. Get: `npx shadcn@latest add https://design.helpmarq.com/r/<name>.json`.
- **MicroKit** (https://microkit.co): 50 microinteractions.
- **interior.dev** (https://interior.dev): 63 microinteractions. License: MIT.
- **Sakuga VFX** (https://sakuga-vfx.vercel.app): Controls with anime-style flashes, impacts, and speed lines. The web components work without a framework. License: MIT.
- **Bencho** (https://bencho.dev): 191 blocks with microinteractions, 41 openly available.
- **CodePen** (https://codepen.io): Home to one-off experiments. Search by material and technique, and see Aaron Iker for buttons that do things and Jhey Tompkins for new CSS in action. License: Public Pens are MIT.
- **Codrops** (https://tympanus.net/codrops/): Demos with explanations and open code for transitions, hover effects, WebGL, and choreographed scrolling.
- **Spline Community** (https://community.spline.design): 3D scenes and objects you can recolor and embed. License: CC BY. Credit the creator.
- **Rive Marketplace** (https://rive.app/marketplace): Interactive vector animation with state machines for characters, icons, and switches. License: CC BY. Credit the creator.

## Shaders

Start with a strong existing shader and adjust its colors and settings to the lighting of your design. Then try writing your own fragment shader.

- **Shaders** (https://shaders.com): Layerable shader components for gradients, cursor trails, distortion, and glow. Works with React, Vue, Svelte, Solid, and plain JS. Get: `npm install shaders`. Import from `shaders/react` (or `/vue`, `/svelte`, `/solid`, `/js`). Agent: MCP: `npx shaders mcp`. License: MIT. Note: WebGPU only. The canvas is transparent without it, so put a suitable background underneath.
- **Unicorn Studio** (https://www.unicorn.studio): A layered effects editor with 90+ presets and custom GLSL. Embeds in React, Next, Vue, and HTML. Agent: MCP available. Note: WebGL2.
- **Glimm** (https://glimm.dev): Shader transitions between pages, 11 KB. Get: `npm install glimm`. Agent: `npx skills add nomanjack/glimm-skill`. Note: React 18+, Next 14+.
- **LYGIA** (https://lygia.xyz): Shader functions for noise, SDFs, color, filters, and lighting. Use `#include` to load them. Get: `npx degit https://github.com/patriciogonzalezvivo/lygia.git lygia`. In-browser resolver: `https://lygia.xyz/resolve.esm.js`. License: Dual (Prosperity and Patron). Read the terms for commercial sites.
- **three.js and TSL** (https://threejs.org): Scenes, materials, and post-processing. TSL lets you write a shader once for WebGL and WebGPU. Get: `npm i three`. License: MIT.
- **React Three Fiber** (https://r3f.docs.pmnd.rs): three.js as React components. drei offers ready-made materials and helpers, and postprocessing adds effects to the rendered frame. Get: `npm i three @react-three/fiber @react-three/drei @react-three/postprocessing`. License: MIT.
- **OGL** (https://github.com/oframe/ogl): A thin WebGL wrapper for when all you need is a full-screen shader. Get: `npm i ogl`.

## Motion

- **Motion** (https://motion.dev): Springs, gestures, layout animation, exits, and scroll effects for React, Vue, and plain JS. Get: `npm i motion`. Agent: `npx motion-ai` installs the `/motion` skill and MCP at `https://mcp.motion.dev` with documentation search. License: MIT.
- **GSAP** (https://gsap.com): Timelines, ScrollTrigger, SplitText, MorphSVG, Flip, and Draggable. All plugins are free. Get: `npm i gsap`. Agent: `npx skills add greensock/gsap-skills`.
- **Lenis** (https://lenis.darkroom.engineering): Smooth scrolling as a base for choreographed scroll effects. Get: `npm i lenis`. License: MIT.
- **Native CSS** (https://developer.chrome.com/docs/css-ui): View Transitions, scroll-driven animation (`animation-timeline`), `@starting-style`, `linear()` for springs, and `interpolate-size`. No library or extra weight. Note: Browser support varies. Use these features to their full extent and add fallbacks for unsupported browsers when you adapt the page.
- **transitions.dev** (https://transitions.dev): Carefully tuned interface transitions by Jakub Antalik with ready-made durations and easing curves. Get: `npx transitions-dev list`, `npx transitions-dev add <name>`, `npx transitions-dev add --free`. Agent: `npx skills add Jakubantalik/transitions.dev` provides `transitions-dev`, `transitions-polish`, and `transitions-ui-generation`. License: Free to use on sites. Republishing as your own library is prohibited.

## Polish

Adding a library gets you to 100%. The 101% High-Craft level starts when you tune it to the design's material and to the physical weight of each action. Play sound only in response to a visitor's gesture.

- **WebHaptics** (https://github.com/lochie/web-haptics): Vibration feedback on phones, with `success`, `nudge`, `error`, and `buzz` presets and custom durations, pauses, and intensities. Get: `npm i web-haptics`. In React, use `const { trigger } = useWebHaptics()` from `web-haptics/react`. Vue and Svelte have their own entry points. Without a framework, use `new WebHaptics().trigger("success")`. A custom pattern: `trigger([{ duration: 80, intensity: 0.8 }, { delay: 50, duration: 100 }])`. Live demo at `haptics.lochie.me`. License: MIT. Note: Repeating one call on every button only gets you to 100%. At 101%, each action has its own weight and pattern.
- **Cuelume** (https://cuelume.dev): 14 interface sounds synthesized on demand for tapping, typing, selecting, toggling, opening and closing, success, error, and transitions. Sound adapts to how the user presses. Switching off plays the on sound backward. Get: `npm install cuelume`, then `import { bind } from "cuelume"; bind();` and the element attributes `data-cuelume-tap`, `data-cuelume-type`, `data-cuelume-select`, `data-cuelume-toggle`. Set the action's weight with `data-cuelume-emphasis`. Note: 9 KB, with no audio files or dependencies.
- **Sherlang** (https://github.com/AnnenkovLabs/sherlang): Shows visitors the site in their language from the start. Reads browser languages, keyboard layouts, the device clock, and network to recognize a Ukrainian in Warsaw or someone on a VPN when IP detection fails. Switches silently when confident and asks in the most likely language when unsure. 148 languages, no dependencies. Get: `npm i github:AnnenkovLabs/sherlang`. Without a bundler, use one `<script>` tag with jsDelivr. Agent: `npx skills add AnnenkovLabs/sherlang`. `sherlang-integrate` adds detection and builds a language picker in the site's style. `sherlang-translate` translates copy into natural language. License: MIT. Note: Build a custom language picker from `result.prompt` in the site's style. Show language names in their own languages without flags.
- **Smooth Caret · movin.design** (https://movin.design/components/inputs/caret/): The caret glides as you type, click, or press the arrow, Home, and End keys. It leaves a short fading trail and blinks only at rest. Plain HTML, CSS, and a script without dependencies. Get: Code on the page after free sign-in. In a framework, call `initFieldCaret(el)` on the mounted field. Installation via shadcn is also available. License: Free for your own and client projects.
- **Smooth Caret Input · WebberUI** (https://webberui.com/docs/smooth-caret-input): A spring-driven line, block, or underline caret with adjustable stiffness and damping. It stays visible when long text scrolls past the field edge and during IME input. React and Tailwind. Get: `npx webberui@latest add smooth-caret-input.en`.
- **Live Caret Input · select.codes** (https://select.codes/components/live-caret-input): Letters enter and leave on springs, the caret glides on its own layer, and selection stretches in rectangles. Four caret styles for single-line or multiline fields. React, Tailwind, and Motion. Get: Code on the component page.
- **Magicaret** (https://magicaret.tink.ink): A gliding caret with a trail for single-line and multiline fields. Plain JS, React, and Vue, with no dependencies. Get: `npm install magicaret`, then `new Magicaret(input, { color: "<palette colour>", size: 2 })`. Note: Set your own `color` to fit the design. The `rainbow`, `neon`, and `fire` presets have their own style.
- **Small native features** (https://developer.mozilla.org/docs/Web/CSS): Built-in browser features for carets (`caret-color`, `caret-shape`, `caret-animation`), selection (`::selection`), scrollbars (`scrollbar-color`, `scrollbar-gutter`), autofill (`:autofill`), checkboxes and sliders (`accent-color`), custom dropdowns (`appearance: base-select`), text height in buttons (`text-box-trim`), fixed-width digits (`font-variant-numeric: tabular-nums`), and instant next-page navigation (Speculation Rules). Note: For a gliding caret, hide the native one and draw your own. Only Chromium browsers support `caret-shape` and `caret-animation` as of December 2026.
- **Fontaine** (https://github.com/unjs/fontaine): Matches fallback font metrics to the intended font so lines stay in place when it loads. Get: `npm install -D fontaine`. Use `FontaineTransform` with Vite or webpack, or `fontaine/postcss`. License: MIT.
- **ThumbHash** (https://evanw.github.io/thumbhash/): A fingerprint of an image in a couple dozen bytes. A blurred copy with the same colors and proportions fills the space while the image loads. Get: `npm i thumbhash`.

## Assets

Keep the site's graphics consistent in style and lighting. Use one source, or one generator with a common reference for the series. Build images into blocks with `full-bleed`, `cutout`, or `breakout` treatments and leave off generic frames.

- **Agent image generator**: If image generation is available, make illustrations, textures, sprites, and characters in the chosen style. Note: Use one model and one style description across the site to keep the graphics consistent.
- **Poly Haven** (https://polyhaven.com): HDRIs, 3D models, and textures. License: CC0.
- **Kenney** (https://kenney.nl/assets): Game assets including sprites, interfaces, 3D, and sounds. License: CC0.
- **Lospec** (https://lospec.com): Pixel art palettes and tutorials.
- **Openverse** (https://openverse.org): Search for openly licensed images and audio.
- **Open museum collections** (https://www.metmuseum.org/art/collection): Public-domain engravings, maps, ornaments, and botanical illustrations from the Metropolitan Museum of Art, Rijksmuseum, and Smithsonian Institution.
- **NASA Image Library** (https://images.nasa.gov): Photos and footage of space and Earth, almost all free of copyright restrictions.
- **Iconify** (https://icon-sets.iconify.design): Search 200+ icon sets in one place. Note: Use one set per site.
- **Pixelarticons** (https://pixelarticons.com): Pixel icons. License: MIT.
- **Fontsource** (https://fontsource.org): Fonts in npm packages you can host without making requests to other servers. Get: `npm i @fontsource-variable/<font>` or `@fontsource/<font>`.
- **gilbarbara/logos** (https://github.com/gilbarbara/logos): About 1 500 real full-color vector logos for brands and tools, the first choice in place of drawn placeholders. License: CC0 (logos remain their owners' trademarks, for nominative use).
- **Simple Icons** (https://simpleicons.org): Monochrome vector brand marks with official hex colors, for when full-color marks are unavailable and for logo rows and social links. License: CC0.
- **VSCode Icons (@iconify-json/vscode-icons)** (https://icon-sets.iconify.design/vscode-icons/): Real color file type icons for document cards, including PDF, Markdown, ZIP, Word, Excel, PowerPoint, and programming languages. License: MIT.
- **Wikimedia Commons** (https://commons.wikimedia.org): An open archive of real photos (CC0, CC BY, CC BY-SA, Public Domain) to stand in for places, crafts, and objects. Check the image at full size and credit it in one footer line. License: CC0 / CC BY / CC BY-SA / Public Domain. Check the individual file.

## Seeing pages

An agent working from memory produces generic pages. First set up a way to open a live page and capture a screenshot.

- **Playwright** (https://playwright.dev): Page screenshots and browser control. Get: `npx playwright screenshot --full-page <url> <file>`. For a phone viewport, use `--viewport-size=390,844`. Agent: MCP: `npx @playwright/mcp@latest`.
- **dembrandt** (https://www.npmjs.com/package/dembrandt): Extracts colors, fonts and sizes, spacing, corner radii, shadows, and motion from a live site, including durations, curves, and hover behavior. Get: Run `npx dembrandt install-browser` once, then `npx dembrandt <url>`. Flags: `--json-only`, `--save-output`.
- **Firecrawl** (https://www.firecrawl.dev): Screenshots and the branding format for site colors, fonts, and spacing in one request. Note: Requires a key.
- **explain-interface** (https://github.com/jakubkrehel/skills): Jakub Krehel's skill explains how a site or effect was made from a live link or screenshot. Get: `npx skills add jakubkrehel/skills --skill explain-interface`.
