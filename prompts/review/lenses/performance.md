# Lens: performance

Find changes that make the program measurably slower, heavier, or more expensive at realistic scale.

State the scale you assume in every finding: how many rows, items, requests, or bytes, and why that number is realistic for this code.

Trace:

- Work that grows with input: a query, request, or file read inside a loop, nested scans over the same collection, repeated sorting or parsing, missing pagination or limits.
- Hot paths: code that runs per request, per frame, per keystroke, per render, or per item of a large list. Blocking I/O or heavy computation on the UI thread or the event loop.
- Waste: independent awaits run one after another, the same value recomputed or refetched, a cache that is never invalidated or never hit, an index the new query cannot use.
- Growth: listeners, timers, caches, and buffers that are added and never released.
- For web pages: a large dependency pulled into the initial bundle, an unoptimized image above the fold, layout shift introduced by late content.

Leave alone: micro-optimizations, code that runs once at startup or on a cold path, speculation about load the product does not have, and advice to add caching without a measured or structural reason.
