<script lang="ts">
  import { onMount, tick } from "svelte";
  import { fuzzyScore } from "../lib/composer/mentions";
  import { useDock } from "../lib/dock/dock.svelte";
  import type { ItemKind } from "../lib/dock/surface-id";
  import { t } from "../lib/i18n.svelte";
  import type { IconName } from "../lib/icons";
  import { modLabel } from "../lib/platform";
  import Icon from "./Icon.svelte";
  import SubagentAvatar from "./SubagentAvatar.svelte";

  /** The page of a new tab: in the menu under "+", and filling an empty panel. */
  let { embedded = false }: { embedded?: boolean } = $props();

  interface Row {
    key: string;
    group: ItemKind | "open";
    label: string;
    icon: IconName;
    detail?: string | undefined;
    count?: number | undefined;
    avatar?: number | undefined;
    shortcut?: string;
    /** Opens it and returns the tab to focus, when the tab is known right away. */
    pick: () => string | undefined;
  }

  const dock = useDock()!;
  const listId = $props.id();
  let input = $state<HTMLInputElement>();
  let list = $state<HTMLDivElement>();
  let query = $state("");
  let selected = $state<string | null>(null);
  /** Groups in the order they first had rows: a list that loads late joins at the end. */
  let order: { query: string; groups: Row["group"][] } = { query: "", groups: [] };

  const headings: Record<Row["group"], string> = $derived({
    open: "",
    chat: t("Chats"),
    file: t("Files"),
    atlas: t("Atlas"),
    terminal: t("Terminals"),
  });

  const commands = $derived.by<Row[]>(() => [
    {
      key: "new-chat",
      group: "open",
      label: t("New chat"),
      icon: "chat",
      pick: () => void dock.newChat(),
    },
    {
      key: "new-terminal",
      group: "open",
      label: t("New terminal"),
      icon: "terminal",
      shortcut: `${modLabel}+Shift+\``,
      pick: () => {
        dock.launcher = false;
        void dock.newTerminal();
        return undefined;
      },
    },
    // The terminal panel is not offered: a new terminal is a tab of its own.
    ...dock.place
      .panels()
      .filter((panel) => panel.id !== "terminal")
      .map((panel): Row => ({
        key: panel.id,
        group: "open",
        label: panel.label,
        icon: panel.icon,
        count: panel.count,
        avatar: panel.avatar,
        pick: () => {
          dock.open(panel.id);
          return panel.id;
        },
      })),
  ]);

  const rows = $derived.by<Row[]>(() => {
    const term = query.trim();
    const found = dock.search(term).flatMap((result): Row[] =>
      // Without a query only chats and pages are recent enough to suggest.
      !term && result.kind !== "chat" && result.kind !== "atlas"
        ? []
        : [
            {
              key: result.id,
              group: result.kind,
              label: result.label,
              icon: result.icon,
              detail: result.detail,
              pick: () => {
                dock.open(result.id);
                return result.id;
              },
            },
          ],
    );
    const matching = term
      ? commands.filter((row) => fuzzyScore(term, row.label) !== null)
      : commands;
    if (order.query !== term) order = { query: term, groups: [] };
    for (const row of found) if (!order.groups.includes(row.group)) order.groups.push(row.group);
    return [...matching, ...order.groups.flatMap((group) => found.filter((row) => row.group === group))];
  });

  const sections = $derived(
    [...new Set(rows.map((row) => row.group))].map((group) => ({
      group,
      rows: rows.filter((row) => row.group === group),
    })),
  );
  const active = $derived(rows.find((row) => row.key === selected) ?? rows[0]);
  const optionId = (row: Row): string => `${listId}-${encodeURIComponent(row.key)}`;

  async function pick(row: Row): Promise<void> {
    const tab = row.pick();
    if (!tab) return;
    await tick();
    // The pane may take the focus itself; otherwise the keyboard stays on the new tab.
    if (document.activeElement !== document.body) return;
    const name = CSS.escape(tab);
    document
      .querySelector<HTMLElement>(`[data-dock-tab="${name}"] [role=tab], [role=tab][data-tab="${name}"]`)
      ?.focus();
  }

  function move(step: 1 | -1): void {
    if (!active) return;
    const next = rows[(rows.indexOf(active) + step + rows.length) % rows.length];
    if (!next) return;
    selected = next.key;
    void tick().then(() =>
      list?.querySelector(`[aria-selected="true"]`)?.scrollIntoView({ block: "nearest" }),
    );
  }

  function onKeydown(event: KeyboardEvent): void {
    if (event.isComposing) return;
    if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      event.preventDefault();
      move(event.key === "ArrowDown" ? 1 : -1);
    } else if (event.key === "Enter") {
      event.preventDefault();
      if (active) void pick(active);
    } else if (event.key === "Escape" && embedded) {
      // The menu closes itself; the empty panel closes with its launcher.
      event.preventDefault();
      event.stopPropagation();
      dock.workspace.toggleDockOpen();
    }
  }

  onMount(() => {
    dock.load();
    // A menu is shown by its parent's mount, after this one: focus once both are done.
    void tick().then(() => input?.focus({ preventScroll: true }));
  });

  $effect(() => {
    if (!embedded || !dock.launcher) return;
    input?.focus({ preventScroll: true });
    dock.launcher = false;
  });
</script>

<div
  class="launcher"
  class:is-embedded={embedded}
  data-testid={embedded ? "right-dock-launcher" : "new-tab-menu"}
>
  <label class="launcher-search">
    <Icon name="search" size={15} />
    <input
      bind:this={input}
      bind:value={query}
      oninput={() => (selected = null)}
      onkeydown={onKeydown}
      type="text"
      role="combobox"
      aria-expanded="true"
      aria-autocomplete="list"
      aria-controls={listId}
      aria-activedescendant={active ? optionId(active) : undefined}
      aria-label={t("Open a file, chat or page")}
      placeholder={t("Open a file, chat or page")}
      autocomplete="off"
      spellcheck="false"
    />
  </label>
  <div class="launcher-list" role="listbox" id={listId} aria-label={t("New tab")} bind:this={list}>
    {#each sections as section (section.group)}
      <div role="group" aria-label={headings[section.group] || undefined}>
        {#if headings[section.group]}<h3 aria-hidden="true">{headings[section.group]}</h3>{/if}
        {#each section.rows as row (row.key)}
          <button
            class="launcher-row"
            type="button"
            role="option"
            id={optionId(row)}
            tabindex="-1"
            aria-selected={active?.key === row.key}
            onpointerdown={(event) => event.preventDefault()}
            onpointermove={() => (selected = row.key)}
            onclick={() => void pick(row)}
          >
            {#if row.avatar !== undefined}
              <SubagentAvatar variant={row.avatar} size={16} />
            {:else}
              <Icon name={row.icon} size={14} />
            {/if}
            <span class="launcher-label">{row.label}</span>
            <span class="launcher-detail">{row.detail ?? ""}</span>
            {#if row.count}<span class="launcher-note">{row.count}</span>{/if}
            {#if row.shortcut}<kbd class="launcher-note">{row.shortcut}</kbd>{/if}
          </button>
        {/each}
      </div>
    {/each}
  </div>
  {#if rows.length === 0}<p role="status">{t("Nothing found")}</p>{/if}
</div>

<style>
  .launcher {
    display: flex;
    flex-direction: column;
    gap: 6px;
    min-height: 0;
    padding: 6px;
  }

  .launcher.is-embedded {
    flex: 1;
    width: 100%;
    max-width: 432px;
    margin-inline: auto;
    padding-top: 12vh;
  }

  .launcher-search {
    display: flex;
    flex: none;
    align-items: center;
    gap: 8px;
    height: 34px;
    padding: 0 10px;
    border-radius: calc(8px * var(--round));
    background: var(--bg);
    color: var(--muted);
  }

  .is-embedded .launcher-search {
    background: var(--surface);
  }

  .launcher-search:focus-within {
    box-shadow: inset 0 0 0 1px var(--primary);
  }

  input {
    flex: 1;
    min-width: 0;
    border: 0;
    outline: none;
    background: transparent;
    color: var(--text);
    font-size: 13px;
  }

  .launcher-list {
    min-height: 0;
    overflow-y: auto;
    overscroll-behavior: contain;
  }

  h3 {
    padding: 10px 10px 4px;
    color: var(--muted);
    font-size: 11.5px;
    font-weight: 550;
  }

  .launcher-row {
    display: flex;
    align-items: center;
    gap: 9px;
    width: 100%;
    height: 30px;
    padding: 0 10px;
    border-radius: calc(7px * var(--round));
    color: var(--text-2);
    font-size: 12.5px;
    text-align: left;
    scroll-margin-block: 4px;
  }

  .launcher-row :global(.icon) {
    flex: none;
    color: var(--muted);
  }

  .launcher-row[aria-selected="true"] {
    background: var(--raised-hover);
    color: var(--text);
  }

  .launcher-label,
  .launcher-detail {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .launcher-label {
    flex: 0 1 auto;
    min-width: 0;
  }

  .launcher-detail {
    flex: 1 1 0;
    min-width: 0;
    color: var(--muted);
    font-size: 12px;
  }

  .launcher-note {
    flex: none;
    color: var(--muted);
    font-family: inherit;
    font-size: 11.5px;
    font-variant-numeric: tabular-nums;
  }

  p {
    padding: 6px 10px 10px;
    color: var(--muted);
    font-size: 12.5px;
  }

  @media (pointer: coarse) {
    .launcher-row { height: 44px; }
  }
</style>
