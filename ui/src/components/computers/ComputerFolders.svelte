<script lang="ts">
  import { onMount, tick } from "svelte";
  import type { ComputerFolders } from "../../../../shared/computers";
  import { folderBrowser } from "../../lib/computers/folder-browser.svelte";
  import { visibleFolders } from "../../lib/computers/folders";
  import { computers } from "../../lib/computers/store.svelte";
  import { computerErrorText } from "../../lib/computers/texts";
  import { t } from "../../lib/i18n.svelte";
  import { selectProjectAt } from "../../lib/server/open";
  import Select from "../controls/Select.svelte";
  import Dialog from "../Dialog.svelte";
  import Icon from "../Icon.svelte";

  /** Unsaved editor files keep the person in the current project. */
  let { dirty }: { dirty: boolean } = $props();

  const online = $derived(computers.list.filter((computer) => computer.status === "online"));
  let id = $state(folderBrowser.request?.computer ?? computers.list.find((computer) => computer.status === "online")?.id ?? computers.list[0]?.id ?? "");
  const computer = $derived(computers.find(id));
  let listing = $state.raw<ComputerFolders>();
  let filter = $state("");
  let loading = $state(false);
  let opening = $state(false);
  let error = $state("");
  let input = $state<HTMLInputElement>();
  let list = $state<HTMLDivElement>();
  let ticket = 0;
  const shown = $derived(visibleFolders(listing?.folders ?? [], filter));
  const offline = $derived(computer?.status !== "online");

  onMount(() => {
    void load();
  });

  const close = () => (folderBrowser.request = null);
  const fail = () => (error = computerErrorText(computers.errorCode, computer?.name ?? "", computers.error));

  /** The previous list stays on screen until the answer is here. */
  async function load(path?: string): Promise<void> {
    const mine = ++ticket;
    loading = true;
    error = "";
    const next = await computers.folders(id, path);
    if (mine !== ticket) return;
    loading = false;
    if (!next) {
      fail();
      return;
    }
    listing = next;
    filter = "";
    await tick();
    input?.focus();
  }

  function choose(next: string): void {
    id = next;
    // Paths of one computer mean nothing on another.
    listing = undefined;
    void load();
  }

  function up(): void {
    if (listing?.parent && !loading) void load(listing.parent);
  }

  function rows(): HTMLButtonElement[] {
    return [...(list?.querySelectorAll<HTMLButtonElement>("button") ?? [])];
  }

  function filterKey(event: KeyboardEvent): void {
    if (event.isComposing) return;
    if (event.key === "Backspace" && !filter) up();
    else if (event.key === "Enter" && filter && shown[0] && !loading) void load(shown[0].path);
    else if (event.key === "ArrowDown") rows()[0]?.focus();
    else return;
    event.preventDefault();
  }

  function listKey(event: KeyboardEvent): void {
    const all = rows();
    const index = all.findIndex((row) => row === document.activeElement);
    if (event.key === "ArrowDown") all[index + 1]?.focus();
    else if (event.key === "ArrowUp") (index > 0 ? all[index - 1] : input)?.focus();
    else if (event.key === "Backspace") up();
    else return;
    event.preventDefault();
  }

  async function open(): Promise<void> {
    if (!listing || loading || opening) return;
    if (dirty) {
      error = t("Save or close modified files in the IDE before switching projects");
      return;
    }
    opening = true;
    error = "";
    const added = await computers.addProject(id, listing.path);
    if (added) {
      try {
        await selectProjectAt({ path: added.path, projectRoot: added.path, location: id });
        close();
      } catch (cause) {
        error = cause instanceof Error ? cause.message : String(cause);
      }
    } else fail();
    opening = false;
  }
</script>

<Dialog title={t("Open a folder on {0}", [computer?.name ?? ""])} onDismiss={close}>
  {#if online.length > 1}
    <Select aria-label={t("Computer")} value={id} options={online.map((entry) => ({ value: entry.id, label: entry.name }))} onchange={choose} />
  {/if}
  <div class="where">
    <button class="st-icon-btn" type="button" aria-label={t("Up")} data-tooltip={t("Up")} disabled={!listing?.parent || loading} onclick={up}>
      <Icon name="arrow-up" size={15} />
    </button>
    <span class="path st-mono" role="status">{listing?.path ?? ""}</span>
  </div>
  <input class="st-input" bind:this={input} bind:value={filter} autocomplete="off" spellcheck="false" aria-label={t("Filter folders")} placeholder={t("Filter folders")} onkeydown={filterKey} />
  <div class="list" class:is-stale={loading} aria-busy={loading} role="group" aria-label={t("Folders")} bind:this={list}>
    {#each shown as folder (folder.path)}
      <!-- The second click of a double click would land in the folder that has just opened. -->
      <button type="button" onkeydown={listKey} onclick={(event) => { if (event.detail < 2 && !loading) void load(folder.path); }}>
        <Icon name={folder.repository ? "folder-git" : "folder"} size={15} />
        <span>{folder.name}</span>
        {#if folder.repository}<span class="sr-only">{t("Git repository")}</span>{/if}
      </button>
    {:else}
      {#if loading}
        <p class="st-hint" role="status">{t("Loading folders")}</p>
      {:else if listing}
        <p class="st-hint">{filter ? t("No results found.") : t("No folders here.")}</p>
      {/if}
    {/each}
  </div>
  {#if offline}
    <p class="st-error" role="alert">{t("{0} is offline", [computer?.name ?? ""])}</p>
  {:else if error}
    <p class="st-error" role="alert">{error}</p>
  {/if}
  {#snippet actions()}
    {#if error && !listing}
      <button class="st-btn st-btn--quiet" type="button" disabled={loading} onclick={() => load()}>{t("Retry")}</button>
    {/if}
    <button class="st-btn st-btn--quiet" type="button" onclick={close}>{t("Cancel")}</button>
    <button class="st-btn st-btn--primary" type="button" disabled={!listing || loading || opening || offline} aria-busy={opening} onclick={open}>{t("Open this folder")}</button>
  {/snippet}
</Dialog>

<style>
  .where { display: flex; align-items: center; gap: 8px; min-width: 0; }
  .path { min-width: 0; color: var(--text-2); font-size: 12px; line-height: 1.5; overflow-wrap: anywhere; }
  .list { display: flex; flex-direction: column; gap: 1px; height: min(280px, 36dvh); overflow-y: auto; overscroll-behavior: contain; transition: opacity var(--t-touch) var(--ease); }
  .list.is-stale { opacity: 0.55; }
  .list button { display: flex; flex: none; align-items: center; gap: 10px; min-height: max(32px, var(--control-h)); padding: 4px 8px; border-radius: calc(6px * var(--round)); color: var(--text-body); font-size: 13px; text-align: start; overflow-wrap: anywhere; user-select: none; }
  .list button:hover, .list button:focus { background: var(--raised); color: var(--text); }
  .list button:focus-visible { outline-offset: -2px; }
  p { margin: 0; }
  .list p { padding: 4px 8px; }
</style>
