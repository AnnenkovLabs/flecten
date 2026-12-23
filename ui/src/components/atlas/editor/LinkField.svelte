<script lang="ts">
  import { onMount, untrack } from "svelte";
  import type { EditorTools } from "../../../lib/atlas/editor-chrome.svelte";
  import { linkAt, linkUrl, setLink, writeLink } from "../../../lib/atlas/editor-inline";
  import { t } from "../../../lib/i18n.svelte";
  import FloatingMenu from "../../FloatingMenu.svelte";

  let { tools, anchor }: { tools: EditorTools; anchor: HTMLElement } = $props();
  let input: HTMLInputElement;
  let url = $state(untrack(() => linkUrl(tools.view.state)));
  const existing = untrack(() => !!linkAt(tools.view.state));

  function close() {
    tools.linking = false;
    tools.view.focus();
  }
  function write(change: ReturnType<typeof writeLink>) {
    if (change) tools.view.dispatch({ ...change, userEvent: "input.format" });
    close();
  }
  function submit(event: SubmitEvent) {
    event.preventDefault();
    if (url.trim()) write(writeLink(tools.view.state, url.trim()));
  }
  onMount(() => { requestAnimationFrame(() => input?.select()); });
</script>

<FloatingMenu {anchor} label={t("Link")} width={320} preferred="below" onClose={() => (tools.linking = false)}>
  <form onsubmit={submit}>
    <input bind:this={input} bind:value={url} class="st-input" type="text" inputmode="url"
      aria-label={t("Link address")} placeholder={t("Paste or type a link")}
      onkeydown={(e) => { if (e.key === "Escape") { e.preventDefault(); e.stopPropagation(); close(); } }} />
    <div>
      {#if existing}
        <button type="button" class="st-btn" onclick={() => write(setLink(tools.view.state, ""))}>{t("Remove link")}</button>
      {/if}
      <button type="submit" class="st-btn st-btn--primary" disabled={!url.trim()}>{t("Apply link")}</button>
    </div>
  </form>
</FloatingMenu>

<style>
  form { display: grid; gap: 8px; padding: 8px; }
  div { display: flex; justify-content: flex-end; gap: 8px; }
</style>
