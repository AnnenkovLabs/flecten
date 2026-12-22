# Better Frontend

A Flecten module for any interface work: sites, product screens, dashboards, single controls, reviews.

## How the context is fed

| Layer | What | When it enters the chat |
| --- | --- | --- |
| Catalog | `description` in the manifest | Always visible in the module list |
| Core | `instructions.md` | On activation, and again after a compaction |
| Steps | `guides/*.md` through the `guides` tool | A pack for the kind of work and the step. The packs of one kind never overlap |
| Topics | The same guides by name | When the work touches charts, forms, effects or an existing product |
| References | `references/*.md` through the module `read` operation | Before code for one library, or when looking for sources |
| Reminder | `hooks/remind.mjs` | Once per context window, when an interface file is written with no guide loaded |

Packs are listed in `runtime.mjs`. A new guide needs a file, a place in a pack or in the topics, and a resource entry in the manifest.

The scripts `look.mjs` and `sweep.mjs` run from the project under test and use its Playwright.

## Sources

The guides are written anew from these works, all under the MIT licence. Texts of the licences are in `licenses/`.

- Dopamine Design 0.5.0, AnnenkovLabs: direction, polish, worn patterns, techniques, catalogs of sources and libraries (`data/`, `references/`)
- Libraries.dev, Jakub Antalik: rules for effects. `references/effect-*.md` and `references/model-*.md` are copies. The models and their kits have their own licence
- Taste Skill 2.6, Leonxlnx: sections, product views, scenes, budgets
- Skills by Jakub Krehel: values for layout, typography, colour, surfaces, motion, accessibility, review. `scripts/sweep.mjs` and `scripts/measure.js` are copies with one change
- Make interfaces feel better, Jakub Krehel: feedback and small mechanics
