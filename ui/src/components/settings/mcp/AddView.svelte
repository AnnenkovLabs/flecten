<script lang="ts">
  import { onMount } from "svelte";
  import { describeDroppedFiles, pickAttachments } from "../../../lib/desktop";
  import { t } from "../../../lib/i18n.svelte";
  import { add } from "../../../lib/mcp/add.svelte";
  import { nav } from "../../../lib/mcp/servers.svelte";
  import Icon from "../../Icon.svelte";
  import CatalogRows from "./CatalogRows.svelte";
  import DraftBatch from "./DraftBatch.svelte";
  import DraftCard from "./DraftCard.svelte";
  import DraftQueue from "./DraftQueue.svelte";
  import FoundServers from "./FoundServers.svelte";

  /** `first`: nothing is added yet, so this is the whole section and there is nowhere to go back to. */
  let { first }: { first: boolean } = $props();
  let dragging = $state(false);
  const reviewing = $derived(add.picked !== null || add.queue.length > 0);
  const back = $derived(!first || reviewing || add.drafts.length > 0);
  const single = $derived(add.picked?.draft ?? (add.drafts.length === 1 ? add.drafts[0] : undefined));
  const results = $derived.by(() => {
    const builtin = new Set((add.popular?.entries ?? []).map((entry) => JSON.stringify(entry.server)));
    const entries = add.results?.entries ?? [];
    return {
      builtin: entries.filter((entry) => builtin.has(JSON.stringify(entry.server))),
      registry: entries.filter((entry) => !builtin.has(JSON.stringify(entry.server))),
    };
  });

  onMount(() => void add.loadHome());

  const extension = (path: string): boolean => path.endsWith(".mcpb") || path.endsWith(".dxt");

  async function open(paths: string[]): Promise<void> {
    const path = paths.find(extension);
    if (path) await add.openFile(path);
    else if (paths.length) add.error = t("This is not an extension file (.mcpb or .dxt).");
  }

  async function drop(event: DragEvent): Promise<void> {
    dragging = false;
    const files = [...(event.dataTransfer?.files ?? [])];
    if (!files.length) return;
    event.preventDefault();
    await open((await describeDroppedFiles(files)).accepted.flatMap((file) => file?.path ?? []));
  }

  function focus(node: HTMLTextAreaElement): void {
    node.focus({ preventScroll: true });
  }
</script>

<div
  class="mcp-add"
  data-file-drop
  class:is-dragging={dragging}
  role="group"
  aria-label={t("Add a server")}
  ondragover={(event) => {
    if (!event.dataTransfer?.types.includes("Files")) return;
    event.preventDefault();
    dragging = true;
  }}
  ondragleave={(event) => {
    if (!event.currentTarget.contains(event.relatedTarget as Node | null)) dragging = false;
  }}
  ondrop={drop}
>
  <div class="mcp-head">
    {#if back}
      <button class="st-icon-btn" type="button" aria-label={t("Back")} data-tooltip={t("Back")} onclick={() => nav.back()}><Icon name="back" size={16} /></button>
    {/if}
    <h2 id="settings-mcp">{back ? t("Add a server") : t("MCP servers")}</h2>
  </div>
  {#if !back}<p class="st-section-description">{t("Services and programs whose tools the agent can use.")}</p>{/if}

  {#if !reviewing}
    <div class="field">
      <Icon name="search" size={15} />
      <textarea
        class="st-textarea"
        rows="1"
        value={add.text}
        placeholder={t("Search, or paste a link, command or config")}
        aria-label={t("Search, or paste a link, command or config")}
        spellcheck="false"
        use:focus
        oninput={(event) => add.setText(event.currentTarget.value)}
        onkeydown={(event) => {
          if (event.key === "Enter" && !event.shiftKey && !event.isComposing) event.preventDefault();
        }}
      ></textarea>
    </div>
  {/if}
  {#if add.error}
    <div class="mcp-actions" role="alert">
      <span class="st-error mcp-grow">{add.error}</span>
      <button class="st-btn st-btn--quiet" type="button" onclick={() => (add.text ? add.retry() : void add.loadHome())}>{t("Try again")}</button>
    </div>
  {/if}

  {#if add.queue.length}
    <DraftQueue />
  {:else if single}
    {#key `${single.id} ${JSON.stringify(single.server)}`}
      <DraftCard draft={single} autoConnect={add.picked?.connect ?? false} onDone={(id) => nav.go({ view: "server", id })} />
    {/key}
  {:else if add.drafts.length > 1}
    <DraftBatch drafts={add.drafts} />
  {:else if add.text.trim().length > 1}
    {#if add.searching && !add.results}<p class="st-hint" role="status">{t("Searching…")}</p>{/if}
    {#if add.results}
      {#if results.builtin.length}<CatalogRows entries={results.builtin} publisher />{/if}
      {#if results.registry.length}
        <div class="mcp-group">
          <h3 class="st-group-title">{t("From the public registry")}</h3>
          <p class="st-hint">{t("Published by anyone. Check the publisher before connecting.")}</p>
          <CatalogRows entries={results.registry} publisher />
        </div>
      {/if}
      {#if !add.results.registry}
        <div class="mcp-actions" role="status">
          <span class="st-hint mcp-grow">{t("The public registry did not answer.")}</span>
          <button class="st-btn st-btn--quiet" type="button" onclick={() => add.retry()}>{t("Try again")}</button>
        </div>
      {:else if !add.searching && !add.results.entries.length}
        <p class="st-hint" role="status">{t("Nothing found. A pasted link, command or config adds any server.")}</p>
      {/if}
    {/if}
  {:else}
    <FoundServers />
    {#if add.popular?.entries.length}
      <div class="mcp-group">
        <h3 class="st-group-title">{t("Popular")}</h3>
        <CatalogRows entries={add.popular.entries} />
      </div>
    {/if}
    <button class="mcp-link file" type="button" onclick={async () => open((await pickAttachments()).map((file) => file.path))}>
      <Icon name="file" size={13} />{t("Open extension file…")}
    </button>
  {/if}
</div>

<style>
  .mcp-add { display: flex; flex-direction: column; gap: 16px; min-width: 0; border-radius: calc(12px * var(--round)); }
  .mcp-add.is-dragging { outline: 1px dashed var(--primary); outline-offset: 8px; }
  .mcp-add > .st-section-description { margin: -8px 0 0; }
  .field { position: relative; display: flex; color: var(--muted); }
  .field > :global(svg) { position: absolute; top: 12px; left: 12px; pointer-events: none; }
  textarea { field-sizing: content; min-height: 40px; max-height: calc(6lh + 20px); padding: 10px 12px 10px 36px; font-size: 13.5px; line-height: 20px; resize: none; overflow-wrap: anywhere; }
  .file { align-self: flex-start; gap: 6px; }
</style>
