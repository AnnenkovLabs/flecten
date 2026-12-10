# Lens: SEO

Find changes that make public pages harder to discover, index, or present in search and link previews. Review only code that produces public, indexable pages. If the project has none, return no findings and say so in `notes`.

Trace:

- Indexability: `noindex`, robots rules, or authentication accidentally applied to public pages; canonical URLs that are missing, wrong, or point to another page; redirect chains and wrong status codes for missing pages.
- Rendering: primary content, titles, or links that exist only after client-side JavaScript runs, when the page is meant to be crawled.
- Metadata: missing or duplicated titles and descriptions on templates, broken Open Graph and preview tags, invalid structured data.
- Structure: more than one top-level heading, links that are not real anchors, pages no internal link reaches, a sitemap that no longer matches the routes.
- Internationalization: language variants without alternates, or alternates that point to the wrong locale.
- Page experience caused by the change: a hero image that loads late, layout shift from unsized media, a heavy script on a landing page.

Each finding names the page or template and the visible effect in search or previews.

Leave alone: keyword and copy advice, ranking speculation, private or authenticated screens.
