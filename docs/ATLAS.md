# Atlas

Atlas keeps notes, plans, specs, milestones, boards and canvases in ordinary files. The project space lives in `<project>/.atlas/`. Commit it with the project so a checkout brings the design decisions and the code they describe together. The personal space lives in `<FLECTEN_PROFILE>/atlas/`, or `~/.flecten/atlas/` without a profile. It follows you across projects. A chat without a project has only the personal space.

Reading an empty space creates nothing. The first write creates its folders. Paths use forward slashes relative to the space root. Hidden entries are ignored. Paths cannot traverse parents, use absolute names or escape through symlinks.

## Pages and milestones

A page is a Markdown file with YAML frontmatter. For example, `specs/auth.md` might contain

```markdown
---
title: Auth
type: spec
author: user
created: "2026-10-01T09:00:00.000Z"
updated: "2026-10-02T10:00:00.000Z"
sources: [src/auth.ts]
tags: [security]
sessions: [s_42]
milestone: Beta
---
Use [[Sessions]] for sign-in. See [cookies](cookies.md).
```

The runtime sets the author and creation time on creation and the update time on every save. Page types are `page`, `note`, `spec`, `plan` and `milestone`. A milestone is a page with `type: milestone`, for example with `status: active` and `due: "2026-11-30"`. Linking a session keeps the body and unrelated YAML fields intact.

**Subpages.** A page named `Auth.md` owns the `Auth/` folder if it exists. Put subpages such as `Auth/Sessions.md` there. Moving, deleting or restoring a page also moves its folder. Set `icon` in page frontmatter or board metadata to one emoji.

Use `[[Auth]]` or `[[specs/auth]]` to refer to the page, `[[Auth|sign-in]]` to show other words and `[[Auth#Sessions]]` to name a section. Letter case does not matter, and a name that two pages share leads to the first one. Links inside code are left alone. A matching link in a chat prompt attaches the file, checking the project before personal notes. Backlinks list pages in the same space that mention the title or path, including Markdown links to the file. Moving a page updates wiki links, relative links and pictures, and canvas cards in the space. Renaming a milestone updates the `milestone` of its pages and tasks. A picture pasted or dropped into a page is saved beside it.

Each source names a file in the project. The runtime compares its most recent Git commit time with the page's update time. Newer sources appear in `outdated` on read. Uncommitted changes do not count. Outside Git this list is empty.

## Boards

A board folder such as `boards/release/` holds `board.json` and a `cards/` directory.

```json
{
  "id": "release",
  "name": "Release",
  "columns": [{"id": "ready", "title": "Ready", "role": "backlog"}],
  "createdAt": "2026-10-01T09:00:00.000Z",
  "updatedAt": "2026-10-01T09:00:00.000Z"
}
```

In `cards/auth.md`, the status names a column ID and the body is the description.

```markdown
---
id: auth
title: Review auth
status: ready
priority: high
author: user
createdAt: "2026-10-01T09:00:00.000Z"
updatedAt: "2026-10-01T09:00:00.000Z"
---
Check the sign-in flow before release.
```

The card revision is the SHA-256 digest of the file. It is returned to clients and omitted from the YAML.

## Canvases

A `.canvas` file uses JSON Canvas 1.0. For example, `login.canvas` can show a page from the space.

```json
{
  "nodes": [
    {
      "id": "auth",
      "type": "file",
      "file": "specs/auth.md",
      "x": 0,
      "y": 0,
      "width": 400,
      "height": 240
    }
  ],
  "edges": []
}
```

## Agents and proposals

Talker, Worker and single sessions use the [atlas tool](TOOLS.md) to list, read, search, write and update cards. New pages and canvases have the author `agent`, kept in the page header or in the `author` field of the canvas. An agent writes over a file only at the version it last read: after any other change the write is refused until it reads again. Agents update their own pages and canvases directly. A canvas the person has saved, or one without an `author`, is the person's. They can move user cards between columns.

An edit to a user page or canvas waits in `<state>/atlas-proposals/<id>.json` with its summary, session, original text, base revision and proposed text. Accept it as written, edit it before accepting, or reject it. Acceptance checks the base revision. A conflict leaves the page and proposal intact.

## Runtime commands

See the [protocol table](PROTOCOL.md#commands) for inputs and results. Use `atlas.tree`, `atlas.search` and `atlas.read` to browse. Search checks titles first, then lines, and returns up to 30 hits by default. Use `atlas.write` with a null expected revision to create, or supply the SHA-256 revision from a read to replace. For example,

```sh
flecten host send '{"type":"atlas.write","space":"project","path":"specs/auth.md","text":"---\ntitle: Auth\n---\nUse [[Sessions]].","expectedRevision":null}'
```

Use `atlas.move` to rename and `atlas.link` to add a session. `atlas.delete` and `atlas.card.delete` return a trash item ID. The trash root is `<state>/atlas-trash` for the project space and `<profile>/atlas-trash` for the personal space. Each deletion stores metadata at `<trash root>/<id>/item.json` and the item at `<trash root>/<id>/files/<original path>`. A page's subpages keep their paths under `files/`.

Use `atlas.trash.list` to list deleted items, newest first, and `atlas.trash.restore` to restore an item by ID. If the original name is taken, Atlas returns the next available path, such as `Auth 2.md`. Older trash directories without item metadata stay on disk. Board commands also include `atlas.board.get`, `atlas.board.save` and `atlas.card.save`. Clients receive `atlas.changed` after changes from the runtime or another editor.

Use `atlas.proposals.list`, `atlas.proposals.accept` and `atlas.proposals.reject` for reviews. `atlas.unfinished` shows interrupted, running, waiting or stopped work and unapplied sandbox commits. `memory.list` and `memory.forget` use the existing [project memory](MEMORY.md) store.

## Importing the old kanban

Pass the saved `flecten.kanban.v1` state to `atlas.import.kanban`. Single-project boards go to that project's `.atlas/boards/` if the project directory exists. Missing projects, multi-project boards and boards for all projects go to the personal space. Column IDs stay unchanged and each card's `columnId` becomes its status. The response lists newly imported board IDs and locations. Repeating the import skips existing board IDs.
