# Third-party notices

The inline file mention node in `ui/src/lib/composer/prompt-schema.ts` follows the atomic mention design in T3Code's `apps/web/src/components/ComposerPromptEditorTiptap.tsx` and coordinate model described in `docs/internals/composer-editors.md`.

The tags in prompts, sent messages and answers are adapted from the same project: the look in `ui/src/tags.css` from `apps/web/src/components/ContextChip.tsx` and `apps/web/src/index.css`, the file paths in `ui/src/lib/link-tags/file-path.ts` from `packages/shared/src/markdownLinks.ts`, and the GitHub references in `ui/src/lib/link-tags/references.ts` from `packages/source-control-github/src/shared/referenceAutolinks.ts`.

Source: https://github.com/pingdotgg/t3code

MIT License

Copyright (c) 2026 T3 Tools Inc.

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.


The bottom beam and audio-band response in `ui/src/components/composer/VoiceGlow.svelte` are independently adapted from Voice Glow, using the existing Flecten palette. No React runtime or package is included.

Source: https://github.com/Jakubantalik/Libraries.dev/tree/main/packages/voice-glow

MIT License

Copyright (c) 2026 Jakub Antalik

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.


The difficulty modes in `prompts/difficulty/` are written for Flecten and contain no text from other projects. Flash draws on ideas from benjamin-plus-skill, nonhuman, ponytail and honey-for-devs. The idea of a Cardinal mode comes from Mera OS.

Sources: https://github.com/JetBrains/benjamin-plus-skill, https://github.com/nagisanzenin/nonhuman, https://github.com/Green-PT/honey-for-devs

## Flamewake

The desktop engine includes Flamewake (Copyright 2026 Flamewake contributors, MIT) and the Geologica font (Copyright 2020 The Geologisk Project Authors, SIL Open Font License 1.1). The packaged app includes both licenses in `licenses/Flamewake-LICENSE` and `licenses/Geologica-OFL.txt`.

## Excalifont

Mermaid diagrams use the Excalifont font (Copyright 2024 by Excalidraw, SIL Open Font License 1.1). The license is in `ui/src/assets/fonts/OFL-Excalifont.txt`.

Source: https://github.com/excalidraw/excalidraw

## Dopamine Engineering

`prompts/lines/github/dopamine-engineering.md` is the `dopamine-engineering` skill from dopamine-talk (Copyright 2026 AnnenkovLabs, MIT License), kept word for word. A GitHub line and the coding tasks it delegates receive it. It is bundled with the app and never fetched at run time.

Source: https://github.com/AnnenkovLabs/dopamine-talk

```
MIT License

Copyright (c) 2026 AnnenkovLabs

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

## Various Slaps

The slap sounds in `vr/src/whip/slaps.ogg` are cut from "Various Slaps" by BuddyGuyTrask,
released into the public domain under CC0 1.0.

Source: https://freesound.org/people/BuddyGuyTrask/sounds/326954

## Music of the VR rounds

The tracks in `vr/src/games/tracks/` are shortened to the length of a round, faded out at the end, brought to one loudness and re-encoded. The game shows title, author and license before each round.

- "Another Step Back" by Of Far Different Nature, CC BY 4.0 (https://creativecommons.org/licenses/by/4.0/). Source: https://opengameart.org/content/another-step-back
- "Furious Freak" and "Neon Laser Horizon" by Kevin MacLeod (incompetech.com), CC BY 4.0 (https://creativecommons.org/licenses/by/4.0/). Source: https://incompetech.com
- "Elevate" by Fupi, CC0 1.0. Source: https://opengameart.org/content/elevate-instrument-tracks

## Blade sounds of the VR rounds

`vr/src/sound/cuts.ogg` is mixed from CC0 1.0 recordings: "Swishes Sound Pack" (https://opengameart.org/content/swishes-sound-pack), "8 wet squish, slurp impacts" (https://opengameart.org/content/8-wet-squish-slurp-impacts) and "2 wooden squish splatter sequences" (https://opengameart.org/content/2-wooden-squish-splatter-sequences) by Independent.nu.

The service logos in `ui/public/mcp-logos` come from Simple Icons (CC0-1.0, https://github.com/simple-icons/simple-icons), gilbarbara/logos (CC0-1.0, https://github.com/gilbarbara/logos) and svgl (MIT, https://github.com/pheralb/svgl). `scripts/sync-mcp-logos.mjs` downloads them. The marks belong to their owners and only show which service a server connects to.

## Agent browser

`playwright-core` 1.60.0 (Copyright Microsoft Corporation, Apache License 2.0) drives the agent browser. `patches/playwright-core@1.60.0.patch` changes how it finds its own `package.json` and `browsers.json` inside the compiled runtime. Its license and notices are in `node_modules/playwright-core/LICENSE`, `NOTICE` and `ThirdPartyNotices.txt`.

Source: https://github.com/microsoft/playwright

Camoufox (Mozilla Public License 2.0) is not part of Flecten. It is downloaded unchanged from its own releases when it is first used.

Source: https://github.com/daijro/camoufox

The developer tools take their scope from Chrome DevTools MCP (Copyright Google LLC, Apache License 2.0). The implementation is Flecten's own.

Source: https://github.com/ChromeDevTools/chrome-devtools-mcp
