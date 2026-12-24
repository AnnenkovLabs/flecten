<script lang="ts">
  import { onMount } from "svelte";
  import { SvelteSet } from "svelte/reactivity";
  import type { LoginImportResult, LoginSite, LoginSource } from "../../../../shared/browser";
  import type { BrowserStore } from "../../lib/browser/store.svelte";
  import { countLabel, formatNumber } from "../../lib/format";
  import { t } from "../../lib/i18n.svelte";
  import Dialog from "../Dialog.svelte";
  import Icon from "../Icon.svelte";
  import SelectBox from "../SelectBox.svelte";
  import BrowserSources from "./BrowserSources.svelte";

  interface Props {
    store: BrowserStore;
    /** A browser chosen on the first offer; without it the saved logins are shown. */
    initial?: LoginSource | undefined;
    onClose: () => void;
  }

  let { store, initial, onClose }: Props = $props();

  /** How many rows are drawn: enough to scroll, few enough that 3,000 sites stay smooth. */
  const DRAWN = 200;
  const FILE_LIMIT = 3_500_000;

  let view = $state<"saved" | "sources" | "pick" | "done">("saved");
  let source = $state<LoginSource>();
  let sources = $state<LoginSource[]>([]);
  let sites = $state.raw<LoginSite[]>([]);
  let result = $state<LoginImportResult>();
  let query = $state("");
  let busy = $state(false);
  let error = $state("");
  let cookies = $state(true);
  let passwords = $state(true);
  const chosen = new SvelteSet<string>();
  let picker = $state<HTMLInputElement>();

  const blocked = $derived(source?.cookies === "blocked" && source.passwords === "blocked");
  const matches = $derived.by(() => {
    const needle = query.trim().toLowerCase();
    return needle ? sites.filter((entry) => entry.site.toLowerCase().includes(needle)) : sites;
  });
  const drawn = $derived(matches.slice(0, DRAWN));
  const kinds = $derived(
    [
      cookies && source?.cookies === "ready" ? ("cookies" as const) : undefined,
      passwords && source?.passwords === "ready" ? ("passwords" as const) : undefined,
    ].filter((kind) => kind !== undefined),
  );
  const title = $derived(
    view === "saved"
      ? t("Saved logins")
      : view === "pick" && source
        ? `${source.browser} · ${source.profile}`
        : t("Bring your logins"),
  );

  /** Where each browser keeps its password export. */
  function exportHint(browser: string): string {
    if (browser === "Safari") return t("In Safari: File, Export, Passwords.");
    if (["Firefox", "Zen", "LibreWolf", "Waterfox"].includes(browser))
      return t("In {0}: Passwords, the menu, Export passwords.", [browser]);
    return t("In {0}: Settings, Passwords, Export passwords.", [browser]);
  }

  async function attempt(work: () => Promise<void>): Promise<void> {
    busy = true;
    error = "";
    try {
      await work();
    } catch (problem) {
      error = problem instanceof Error ? problem.message : String(problem);
    } finally {
      busy = false;
    }
  }

  function showSaved(): void {
    view = "saved";
    query = "";
    sites = [];
    void attempt(async () => {
      sites = (await store.command({ action: "logins.list" })).sites ?? [];
    });
  }

  function showSources(): void {
    view = "sources";
    void attempt(async () => {
      sources = (await store.command({ action: "logins.sources" })).sources ?? [];
    });
  }

  function pick(next: LoginSource): void {
    view = "pick";
    source = next;
    query = "";
    sites = [];
    chosen.clear();
    cookies = true;
    passwords = true;
    store.declineImport();
    if (next.cookies === "blocked" && next.passwords === "blocked") return;
    void attempt(async () => {
      // A keychain prompt of the system may wait for the person here.
      sites = (await store.command({ action: "logins.sites", source: next.id }, 180_000)).sites ?? [];
    });
  }

  function toggle(site: string, on: boolean): void {
    if (on) chosen.add(site);
    else chosen.delete(site);
  }

  function toggleAll(on: boolean): void {
    chosen.clear();
    if (on) for (const entry of sites) chosen.add(entry.site);
  }

  function finish(imported: LoginImportResult | undefined): void {
    result = imported;
    view = "done";
  }

  function bring(): void {
    if (!source) return;
    const command = { action: "logins.import" as const, source: source.id, sites: [...chosen], kinds };
    void attempt(async () => finish((await store.command(command, 180_000)).imported));
  }

  async function readFile(input: HTMLInputElement): Promise<void> {
    const file = input.files?.[0];
    input.value = "";
    if (!file) return;
    await attempt(async () => {
      const text = await file.text();
      if (text.length > FILE_LIMIT) throw new Error(t("The file is too large."));
      store.declineImport();
      finish((await store.command({ action: "logins.importFile", text }, 60_000)).imported);
    });
  }

  function remove(site: string): void {
    void attempt(async () => {
      await store.command({ action: "logins.remove", sites: [site] });
      sites = sites.filter((entry) => entry.site !== site);
    });
  }

  onMount(() => {
    if (initial) pick(initial);
    else showSaved();
  });
</script>

{#snippet has(entry: LoginSite)}
  <span class="has">
    {#if entry.cookies}<span>{t("Cookies")}</span>{/if}
    {#if entry.passwords}<span><Icon name="key" size={11} />{t("Password")}</span>{/if}
  </span>
{/snippet}

{#snippet search()}
  <div class="st-search">
    <Icon name="search" size={14} />
    <input type="search" aria-label={t("Search sites")} placeholder={t("Search sites")} bind:value={query} />
  </div>
{/snippet}

{#snippet rest()}
  {#if matches.length > DRAWN}
    <li class="note">{t("Search to reach the other {0}.", [countLabel(matches.length - DRAWN, "site")])}</li>
  {/if}
{/snippet}

{#snippet file()}
  <button class="st-btn st-btn--quiet file" type="button" disabled={busy} onclick={() => picker?.click()}>
    <Icon name="file" size={14} />{t("Choose a password file")}
  </button>
{/snippet}

<Dialog {title} onDismiss={onClose}>
  {#if view === "saved"}
    {#if sites.length}
      {@render search()}
      <ul class="list">
        {#each drawn as entry (entry.site)}
          <li>
            <span class="site">{entry.site}</span>
            {@render has(entry)}
            <button class="st-icon-btn remove" type="button" disabled={busy} aria-label={t("Remove {0}", [entry.site])} data-tooltip={t("Remove")} onclick={() => remove(entry.site)}>
              <Icon name="trash" size={14} />
            </button>
          </li>
        {/each}
        {@render rest()}
      </ul>
    {:else if !busy}
      <p class="note">{t("No saved logins yet. Bring them from a browser you already use.")}</p>
    {/if}
  {:else if view === "sources"}
    <p class="note">{t("The agent can use sites where you are already signed in. You choose which.")}</p>
    <BrowserSources {sources} onPick={pick} />
    {#if !busy && !sources.length}<p class="note">{t("No other browser was found on this computer.")}</p>{/if}
    {@render file()}
  {:else if view === "pick" && source}
    {#if blocked}
      <p class="note">{t("{0} lets no other program read these.", [source.browser])}</p>
      <p class="note">{exportHint(source.browser)}</p>
      {@render file()}
    {:else}
      {#if sites.length}
        {@render search()}
        <div class="all">
          <SelectBox
            variant="all"
            label={t("All sites")}
            caption={`${t("All sites")} (${formatNumber(sites.length)})`}
            checked={chosen.size === sites.length}
            onchange={toggleAll}
          />
        </div>
        <ul class="list pick">
          {#each drawn as entry (entry.site)}
            <li>
              <SelectBox variant="all" label={entry.site} caption={entry.site} checked={chosen.has(entry.site)} onchange={(on) => toggle(entry.site, on)} />
              {@render has(entry)}
            </li>
          {/each}
          {@render rest()}
        </ul>
        <div class="kinds">
          <label class="st-switch">
            <span class="st-switch-copy">
              <strong>{t("Cookies")}</strong>
              {#if source.cookies === "blocked"}<span>{t("{0} lets no other program read these.", [source.browser])}</span>{/if}
            </span>
            <input type="checkbox" role="switch" disabled={source.cookies === "blocked"} checked={cookies && source.cookies === "ready"} onchange={(event) => (cookies = event.currentTarget.checked)} />
            <span class="st-switch-track" aria-hidden="true"></span>
          </label>
          <label class="st-switch">
            <span class="st-switch-copy">
              <strong>{t("Passwords")}</strong>
              {#if source.passwords === "blocked"}<span>{exportHint(source.browser)}</span>{/if}
            </span>
            <input type="checkbox" role="switch" disabled={source.passwords === "blocked"} checked={passwords && source.passwords === "ready"} onchange={(event) => (passwords = event.currentTarget.checked)} />
            <span class="st-switch-track" aria-hidden="true"></span>
          </label>
        </div>
        {#if source.passwords === "blocked"}{@render file()}{/if}
      {:else if !busy && !error}
        <p class="note">{t("This profile has no saved logins.")}</p>
        {@render file()}
      {/if}
    {/if}
  {:else if view === "done" && result}
    <p class="ready" role="status">
      {result.sites === 1 ? t("1 site is ready") : t("{0} are ready", [countLabel(result.sites, "site")])}
    </p>
    {#if result.unreadable > 0}<p class="note">{t("Could not be read: {0}", [formatNumber(result.unreadable)])}</p>{/if}
  {/if}
  {#if busy}<p class="note" role="status">{t("Loading…")}</p>{/if}
  {#if error}<p class="st-error" role="alert">{error}</p>{/if}
  <input bind:this={picker} type="file" accept=".csv,text/csv" hidden onchange={(event) => void readFile(event.currentTarget)} />

  {#snippet actions()}
    {#if view === "saved"}
      <button class="st-btn" type="button" onclick={onClose}>{t("Close")}</button>
      <button class="st-btn st-btn--primary" type="button" onclick={showSources}>{t("Import from a browser")}</button>
    {:else if view === "done"}
      <button class="st-btn" type="button" onclick={showSaved}>{t("Saved logins")}</button>
      <button class="st-btn st-btn--primary" type="button" onclick={onClose}>{t("Done")}</button>
    {:else}
      <button class="st-btn" type="button" onclick={onClose}>{t("Cancel")}</button>
      {#if view === "pick" && !blocked}
        <button class="st-btn st-btn--primary" type="button" disabled={busy || !chosen.size || !kinds.length} onclick={bring}>
          {chosen.size ? t("Import {0}", [countLabel(chosen.size, "site")]) : t("Import")}
        </button>
      {/if}
    {/if}
  {/snippet}
</Dialog>

<style>
  .note {
    color: var(--muted);
    font-size: 13px;
    line-height: 1.5;
    text-wrap: pretty;
  }

  .ready {
    color: var(--text);
    font-size: 15px;
  }

  .all {
    display: flex;
    margin-block: -6px;
  }

  .all :global(.select.is-all) {
    margin-left: 0;
  }

  .list {
    display: flex;
    flex-direction: column;
    max-height: min(300px, 34vh);
    margin: 0;
    padding: 0;
    /* The wide hit areas of the row buttons must not add a sideways scrollbar. */
    overflow: hidden auto;
    overscroll-behavior: contain;
    list-style: none;
  }

  li {
    display: flex;
    flex: none;
    align-items: center;
    gap: 10px;
    min-height: 36px;
    border-bottom: 1px solid var(--line);
  }

  li:last-child {
    border-bottom: 0;
  }

  .site {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    color: var(--text-body);
    font-size: 13px;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  /* The whole name toggles its row. */
  .pick :global(.select.is-all) {
    flex: 1;
    width: auto;
    min-width: 0;
    margin: 0;
  }

  .pick :global(.select-copy) {
    overflow: hidden;
    color: var(--text-body);
    font-size: 13px;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .has {
    display: flex;
    flex: none;
    gap: 10px;
    padding-right: 6px;
    color: var(--muted);
    font-size: 11.5px;
  }

  .has span {
    display: inline-flex;
    align-items: center;
    gap: 4px;
  }

  .remove {
    width: var(--control-sm-h);
    height: var(--control-sm-h);
  }

  .kinds {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 24px;
  }

  .file {
    justify-self: start;
  }
</style>
