# Finish: look at the result

Look in a real browser, at the running result. Code that reads well can look wrong. There are two looks: find and fix, then confirm. Taste is not scored. Breakage is.

## First look: with eyes

1. Open at 1440 by 900 and at 390 by 844. For an app also the real minimum window.
2. Quarter size: is there one dominant thing, are the groups clear, is anything scattered?
3. Full size, both widths, the whole page and not only the first view: line breaks of headings, crops of pictures, alignment of edges, things that should share one centre, words that stick out of a drawn label, distance between neighbours, clipped shadows and rings.
4. Say in three seconds what this is and what to do. If you cannot, fix the first view.
5. Cover the labels of every control. Is the choice still visible?
6. Compare the weakest part with the best reference or the best screen of the project. Fix that part and not the strongest one.

## Then: by facts

This module has two scripts. They run from a project that has `playwright`. `CHROME_PATH` points them to an installed Chrome or Chromium when the one of Playwright is missing. The `guides` tool prints their full paths under this guide.

- `look.mjs <url>` saves pictures at both widths and lists facts: native selects and date fields, monospace outside code, controls without names, small targets, pictures without alternatives, skipped heading levels, section headings with different left edges, `transition: all`, number of font files, console errors, sideways scroll. A fact is a question to you and not a verdict.
- `sweep.mjs <base-url> <route>... [--step 40] [--at 639,640]` measures every width from 320 to 1920 and names the element that sticks out. Add both sides of every breakpoint to `--at`.

Without Playwright use the browser tools of the session, or tell the user that nobody has looked at the result.

## By hand

- The main task from start to end with a mouse, then with only the keyboard.
- Back, reload, double click, slow network, an error of the server.
- Both themes, reduced motion, zoom at 200 percent.
- The longest and the shortest real content.
- Touch: is everything that hover shows available?

## Adaptation is a design

A phone version is composed again and keeps the character: the hero is cropped for the tall frame, the headline breaks in other places, one signature moment stays, heavy scenes get a still picture or a lighter version. Shrinking the desktop is not adaptation. Repair of widths does not redesign the wide version.

## Speed

- Largest contentful paint under 2.5 s on a middle phone, interaction to next paint under 200 ms, layout shift under 0.1.
- Hero picture up to 400 KB, others up to 250 KB, AVIF or WebP, `srcset` and `sizes`. The hero loads with `fetchpriority="high"`, all below the first view with `loading="lazy"`.
- Scripts for scenes load after the first paint. Scenes outside the view and in a hidden tab stand still.

## Report

What was done and where it can be seen. What was checked and in which sizes. What was not checked. Which facts are assumed or missing. No praise of the design.
