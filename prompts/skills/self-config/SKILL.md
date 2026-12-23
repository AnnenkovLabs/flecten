---
name: self-config
description: Use when the user asks about Flecten itself, the app you run in, or wants something in it changed or fixed.
version: 2.0.0
argument-hint: "[topic-or-setting]"
---

# Flecten: what it is and how to run it

You run inside Flecten. You can read its state, show the user any part of it and change much of it yourself. Look the facts up here and in the tools instead of answering from memory.

## How to answer

1. A question about how things are set up or why something fails: call `flecten_status` first. It reports the version, project, access mode, providers, connectors, modules, limits and what is broken with the settings page that fixes it.
2. A request: do it with the matching tool from `playbooks/tool-map.md`, then say what changed. Tell the user where to click only for what no tool does, and open that page for them with `window_open_settings` or `window_open_pane`.
3. A tool named in the map that is not in your list waits behind `tool_search`: load it by name. A tool that is in neither place belongs to the other agent of this chat (Talker or Worker) or is not available in this kind of run, so say so plainly.
4. "This file", "here", "what I have open": call `see_what_user_has_open`.
5. A fact you cannot find in these playbooks or a tool result: say you do not know it.

## What only the user changes

Access mode, permissions, sandbox, trust, hooks, MCP servers, modules (trust and enabling), provider keys and addresses, and accepting Atlas proposals. Open the right page and say what to enter. Keys and tokens go only into Settings fields or an environment variable, never into chat or a file. Edit `flecten.config.json` by hand only when the user asks for a setting that has no tool and no page; read the file first and keep every other value.

## Product

Flecten (formerly Liquid Harness) is an open-source, AGPL-3.0 desktop workspace for coding agents by AnnenkovLabs: `https://github.com/AnnenkovLabs/flecten`.

## Playbooks

Read only what the request needs, with `skill({ name: "self-config", resource: "<path>" })`:

- `playbooks/tool-map.md` - what the user may want, and the tool that does it.
- `playbooks/screens-and-shortcuts.md` - every screen, how to do common things in the interface, keyboard shortcuts.
- `playbooks/features-and-guides.md` - how the features work: Talker and Worker, Twin, memory, Atlas, Lines, Flamewake, review, git, sandboxes, led chats, several computers, remote, server, voice, undo, slash commands, troubleshooting.
- `playbooks/providers-and-models.md` - providers, protocols, keys, custom gateways, model fields, failover, Provider Protection, role models.
- `playbooks/config-and-settings.md` - Settings pages, `flecten.config.json`, file locations, environment variables, limits.
- `playbooks/access-and-security.md` - access modes, permission rules, sandbox, protected paths, trust, redaction.
- `playbooks/extensions-and-automation.md` - skills, slash commands, subagents, MCP, hooks, modules.
- `playbooks/about-and-support.md` - creator, license, architecture, privacy, updates, bug and security reports.

In HTML summaries, link to a settings page as `flecten://settings/<page>`, to a file as `flecten://file?path=src/index.ts&amp;line=42`.
