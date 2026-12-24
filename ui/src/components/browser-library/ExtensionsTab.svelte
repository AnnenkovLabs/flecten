<script lang="ts">
  import { onMount } from "svelte";
  import { SvelteMap } from "svelte/reactivity";
  import type { BrowserLibraryReply, ExtensionOffer } from "../../../../shared/browser-library";
  import { ask } from "../../lib/browser-library/api";
  import { type Failure, failureOf } from "../../lib/browser-library/extensions";
  import { folderOf } from "../../lib/browser-library/folder";
  import { Load, problemText } from "../../lib/browser-library/load.svelte";
  import { getDesktop } from "../../lib/desktop";
  import { t } from "../../lib/i18n.svelte";
  import Icon from "../Icon.svelte";
  import ExtensionInstall from "./ExtensionInstall.svelte";
  import ExtensionRow from "./ExtensionRow.svelte";
  import ListState from "./ListState.svelte";

  const extensions = new Load(() => ask("extensions", { action: "extensions.list" }));
  const pathForFile = getDesktop()?.pathForFile;
  const id = $props.id();
  /** By extension, for as long as the tab is open. */
  const failures = new SvelteMap<string, Failure>();
  let from = $state("");
  let offer = $state.raw<{ from: string; offer: ExtensionOffer }>();
  let checking = $state(false);
  let error = $state("");
  let folder = $state<HTMLInputElement>();

  async function inspect(source: string): Promise<void> {
    if (!source) return;
    checking = true;
    error = "";
    offer = undefined;
    try {
      // The package is downloaded to be read.
      offer = { from: source, offer: await ask("offer", { action: "extensions.inspect", from: source }, 5 * 60_000) };
    } catch (problem) {
      error = problemText(problem);
    } finally {
      checking = false;
    }
  }

  function chooseFolder(input: HTMLInputElement): void {
    const file = input.files?.[0];
    const path = file ? pathForFile?.(file) : undefined;
    input.value = "";
    if (!file || !path) return;
    from = folderOf(path, file.webkitRelativePath);
    void inspect(from);
  }

  async function installed(reply: BrowserLibraryReply, other?: string): Promise<void> {
    const failure = failureOf(reply, other);
    if (reply.extension && failure) failures.set(reply.extension.id, failure);
    offer = undefined;
    from = "";
    await extensions.load();
  }

  onMount(() => void extensions.load());
</script>

<div class="bl-stack">
  <form class="st-field" onsubmit={(event) => { event.preventDefault(); void inspect(from.trim()); }}>
    <label class="st-label" for={id}>{t("Add an extension")}</label>
    <div class="bl-line">
      <input {id} class="st-input bl-grow" maxlength="4096" autocomplete="off" spellcheck="false" placeholder={t("Paste a store address, or choose a folder")} bind:value={from} />
      {#if pathForFile}
        <button class="st-btn st-btn--quiet" type="button" disabled={checking} onclick={() => folder?.click()}>
          <Icon name="folder" size={14} />{t("Choose folder")}
        </button>
      {/if}
      <button class="st-btn st-btn--primary" type="submit" disabled={checking || !from.trim()}>{t("Check")}</button>
    </div>
    <input bind:this={folder} type="file" webkitdirectory hidden onchange={(event) => chooseFolder(event.currentTarget)} />
  </form>

  {#if checking}<p class="st-hint" role="status">{t("Reading the extension…")}</p>{/if}
  {#if error}<p class="st-error" role="alert">{error}</p>{/if}
  {#if offer}
    {#key offer}
      <ExtensionInstall from={offer.from} offer={offer.offer} onDone={installed} onCancel={() => (offer = undefined)} />
    {/key}
  {/if}

  <ListState
    loaded={extensions.value !== undefined}
    error={extensions.error}
    empty={!extensions.value?.length}
    emptyText={t("No extensions yet.")}
    onRetry={() => void extensions.load()}
  >
    <ul class="bl-frame bl-items">
      {#each extensions.value ?? [] as extension (extension.id)}
        <ExtensionRow {extension} list={extensions} {failures} />
      {/each}
    </ul>
    <p class="st-hint">{t("Each browser keeps an extension's own settings for itself.")}</p>
  </ListState>
</div>
