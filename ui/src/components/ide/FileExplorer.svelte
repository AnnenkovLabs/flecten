<script lang="ts">
  import { browser } from "../../lib/remote/state.svelte";
  import { untrack } from "svelte";
  import { copyText } from "../../lib/clipboard.svelte";
  import { revealPath } from "../../lib/desktop";
  import { splitPath } from "../../lib/file-text";
  import { t } from "../../lib/i18n.svelte";
  import type { IdeWorkspace } from "../../lib/ide.svelte";
  import { type FileNode, fileTree } from "../../lib/ide-tree";
  import { fileIcon } from "../../lib/ide/editor";
  import FloatingMenu from "../FloatingMenu.svelte";
  import { toast } from "../../lib/toast.svelte";
  import Icon from "../Icon.svelte";
  import "./explorer.css";

  let { ide, project, onOpen, onOperation, onChooseProject }: {
    ide: IdeWorkspace; project: string; onOpen: (path: string) => void;
    onOperation: (operation: "create-file" | "create-folder" | "rename" | "trash", path: string) => void;
    onChooseProject: () => void;
  } = $props();

  let query = $state("");
  let expanded = $state<string[]>([]);
  let selected = $state("");
  let directory = $state(false);
  let filter: HTMLInputElement;
  let menu = $state<{ anchor: HTMLElement; point?: { x: number; y: number } } | null>(null);
  const menuId = $props.id();
  const filtering = $derived(!!query.trim());
  const partialNotice = $derived(ide.filesLimited && !ide.filesError
    ? t("Only part of this folder is shown. Open a subfolder to see more files.")
    : undefined);
  const partialId = `${menuId}-partial`;
  const openLabel = $derived(t("Open project folder"));

  const nodes = $derived(fileTree(ide.files, query, ide.directories));
  const parent = $derived(directory ? selected : splitPath(selected).dir.slice(0, -1));
  const gitBadges = $derived.by(() => {
    const map = new Map<string, { code: string; kind: "added" | "modified" | "deleted" }>();
    for (const entry of ide.git.status?.entries ?? []) {
      const raw = entry.worktree.trim() || entry.index.trim();
      if (!raw) continue;
      if (raw === "?" || raw === "A") map.set(entry.path, { code: raw === "?" ? "U" : "A", kind: "added" });
      else if (raw === "D") map.set(entry.path, { code: "D", kind: "deleted" });
      else map.set(entry.path, { code: raw, kind: "modified" });
    }
    return map;
  });

  function toggle(path: string): void {
    expanded = expanded.includes(path) ? expanded.filter((entry) => entry !== path) : [...expanded, path];
  }
  function context(event: MouseEvent | KeyboardEvent, node: FileNode): void {
    event.preventDefault(); selected = node.path; directory = node.directory;
    const anchor = event.currentTarget as HTMLElement;
    menu = event instanceof MouseEvent && event.type === "contextmenu"
      ? { anchor, point: { x: event.clientX, y: event.clientY } }
      : { anchor };
  }
  function dismiss(): void {
    menu?.anchor.focus({ preventScroll: true });
    menu = null;
  }
  function clearFilter(): void {
    query = "";
    filter.focus();
  }
  function act(operation: "create-file" | "create-folder" | "rename" | "trash"): void {
    dismiss(); onOperation(operation, operation === "create-file" || operation === "create-folder" ? parent : selected);
  }
  function treeKey(event: KeyboardEvent, node: FileNode): void {
    if (event.key === "F2") { event.preventDefault(); onOperation("rename", node.path); return; }
    if (event.key === "Delete") { event.preventDefault(); onOperation("trash", node.path); return; }
    if (event.key === "ContextMenu" || (event.shiftKey && event.key === "F10")) { context(event, node); return; }
    const current = event.currentTarget as HTMLElement;
    const entries = [...current.closest(".tree")!.querySelectorAll<HTMLButtonElement>(".entry")];
    const index = entries.indexOf(current as HTMLButtonElement);
    if (["ArrowDown", "ArrowUp", "Home", "End"].includes(event.key)) {
      event.preventDefault();
      const next = event.key === "Home" ? 0 : event.key === "End" ? entries.length - 1 : Math.max(0, Math.min(entries.length - 1, index + (event.key === "ArrowDown" ? 1 : -1)));
      entries[next]?.focus();
    } else if (event.key === "ArrowRight" && node.directory) {
      event.preventDefault();
      if (!filtering && !expanded.includes(node.path)) toggle(node.path);
      else if (node.children.length) entries[index + 1]?.focus();
    } else if (event.key === "ArrowLeft") {
      event.preventDefault();
      if (node.directory && !filtering && expanded.includes(node.path)) toggle(node.path);
      else entries.find((entry) => entry.dataset.path === splitPath(node.path).dir.slice(0, -1))?.focus();
    }
  }
  $effect(() => {
    const path = ide.activePath;
    if (path) untrack(() => {
      const parts = path.split("/"); parts.pop();
      const ancestors = parts.map((_, index) => parts.slice(0, index + 1).join("/"));
      expanded = [...new Set([...expanded, ...ancestors])];
    });
  });
</script>

<aside class="explorer" aria-label={t("Project files")}>
  <div class="project-head">
    <strong data-tooltip={project}>{project}</strong>
    <div>
      <button type="button" aria-label={t("New file")} data-tooltip={t("New file")} onclick={() => onOperation("create-file", parent)}><Icon name="plus" size={14} /></button>
      <button type="button" aria-label={t("New folder")} data-tooltip={t("New folder")} onclick={() => onOperation("create-folder", parent)}><Icon name="folder-plus" size={14} /></button>
      <button type="button" aria-label={t("Refresh files")} data-tooltip={t("Refresh files")} onclick={() => void ide.requestRefresh()}><Icon name="refresh" size={13} /></button>
      <button type="button" aria-label={t("Collapse folders")} data-tooltip={t("Collapse folders")} onclick={() => (expanded = [])}><Icon name="layers" size={13} /></button>
      {#if !browser}<button type="button" class="open-folder" aria-label={openLabel}
        data-tooltip={partialNotice ? `${openLabel}\n${partialNotice}` : openLabel} onclick={onChooseProject}>
        <Icon name="folder" size={14} />
        {#if partialNotice}<span class="index-indicator" id={partialId} role="img" aria-label={partialNotice}>!</span>{/if}
      </button>{/if}
    </div>
  </div>
  <div class="filter">
    <Icon name="search" size={14} />
    <input aria-label={t("Filter files")} aria-describedby={partialNotice ? partialId : undefined}
      placeholder={t("Filter files")} bind:this={filter} bind:value={query}
      onkeydown={(event) => {
        if (event.isComposing) return;
        if (event.key === "Escape" && query) { event.preventDefault(); clearFilter(); }
        if (event.key === "ArrowDown" && nodes.length) {
          event.preventDefault();
          filter.closest(".explorer")?.querySelector<HTMLButtonElement>(".entry")?.focus();
        }
      }} />
    {#if query}
      <button type="button" aria-label={t("Clear search")} data-tooltip={t("Clear search")} onclick={clearFilter}><Icon name="x" size={14} /></button>
    {/if}
  </div>
  <div class="tree">
    {#if ide.filesError}<p role="alert">{ide.filesError}</p><button class="retry" type="button" onclick={() => void ide.requestRefresh()}>{t("Retry")}</button>
    {:else if ide.loadingFiles && ide.files.length === 0}<p role="status">{t("Loading files…")}</p>
    {:else}
      {#if partialNotice && (filtering || !nodes.length)}<p class="limited" role="status">{partialNotice}</p>{/if}
      {#if nodes.length}{@render entries(nodes, 0)}
      {:else if !partialNotice}<p role="status">{filtering ? t("No files found. Change the filter.") : t("This project has no files yet. Create your first file with the + button.")}</p>{/if}
    {/if}
  </div>
</aside>

{#if menu}
  <FloatingMenu id={menuId} class="file-menu ide-action-menu" role="menu" anchor={menu?.anchor ?? null}
    point={menu?.point} width={258} preferred="below" label={t("Actions for {0}", [selected])} onClose={() => menu = null}>
    <button role="menuitem" tabindex="-1" type="button" onclick={() => act("create-file")}><Icon name="plus" size={14} />{t("New file")}</button>
    <button role="menuitem" tabindex="-1" type="button" onclick={() => act("create-folder")}><Icon name="folder-plus" size={14} />{t("New folder")}</button>
    <button role="menuitem" tabindex="-1" type="button" onclick={() => { dismiss(); void copyText(selected); }}><Icon name="copy" size={14} />{t("Copy path")}</button>
    {#if !browser}<button role="menuitem" tabindex="-1" type="button" onclick={() => { dismiss(); void revealPath(selected).catch((error) => toast.error(error instanceof Error ? error.message : String(error))); }}><Icon name="folder" size={14} />{t("Open in file manager")}</button>{/if}
    <button role="menuitem" tabindex="-1" type="button" onclick={() => act("rename")}><Icon name="edit" size={14} />{t("Rename / move")}<kbd>F2</kbd></button>
    <div class="ide-menu-divider"></div>
    <button role="menuitem" tabindex="-1" class="danger" type="button" onclick={() => act("trash")}><Icon name="trash" size={14} />{t("Delete")}<kbd>Del</kbd></button>
  </FloatingMenu>
{/if}

{#snippet entries(nodes: FileNode[], depth: number)}
  {#each nodes as node (node.path)}
    {@const badge = !node.directory ? gitBadges.get(node.path) : undefined}
    {@const tint = !node.directory ? fileIcon(node.path) : null}
    <div class="tree-row" class:active={!node.directory && node.path === ide.activePath} class:git-modified={badge?.kind === "modified"} class:git-added={badge?.kind === "added"} class:git-deleted={badge?.kind === "deleted"}>
      {#if depth > 0}
        <span class="indent-guides" aria-hidden="true">
          {#each Array(depth) as _, level (level)}<span class="guide" style:left={`${17 + level * 14}px`}></span>{/each}
        </span>
      {/if}
      <button class="entry" type="button" style:padding-left={`${12 + depth * 14}px`} data-path={node.path} data-tooltip={node.path} data-tooltip-side="right" aria-expanded={node.directory ? filtering || expanded.includes(node.path) : undefined} aria-current={!node.directory && node.path === ide.activePath ? "page" : undefined} onfocus={() => { selected = node.path; directory = node.directory; }} onclick={() => (node.directory ? toggle(node.path) : onOpen(node.path))} onkeydown={(event) => treeKey(event, node)} oncontextmenu={(event) => context(event, node)}>
        {#if node.directory}<Icon name={!expanded.includes(node.path) && !filtering ? "chevron-right" : "chevron-down"} size={12} /><Icon name="folder" size={14} />{:else}<span class="file-indent"></span><span class="file-tint" style:color={tint?.color}><Icon name="file" size={14} /></span>{/if}
        <span class="node-name">{node.name}</span>
      </button>
      {#if badge}<span class="git-badge" aria-hidden="true">{badge.code}</span>{/if}
      <button class="row-actions" type="button" aria-haspopup="menu" aria-controls={menu && selected === node.path ? menuId : undefined} aria-expanded={!!menu && selected === node.path} aria-label={t("Actions for {0}", [node.path])} data-tooltip={t("Actions for {0}", [node.path])} onclick={(event) => context(event, node)} onkeydown={(event) => { if (event.key === "ArrowDown") context(event, node); }}><Icon name="more" size={14} /></button>
    </div>
    {#if node.directory && (filtering || expanded.includes(node.path))}{@render entries(node.children, depth + 1)}{/if}
  {/each}
{/snippet}
