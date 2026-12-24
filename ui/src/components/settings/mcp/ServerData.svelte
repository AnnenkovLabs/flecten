<script lang="ts">
  import { t } from "../../../lib/i18n.svelte";
  import type { ExtensionPrompt } from "../../../lib/settings/extension-types";
  import { extensions } from "../../../lib/settings/extensions.svelte";
  import Icon from "../../Icon.svelte";

  let { id }: { id: string } = $props();
  const catalog = $derived(extensions.mcp?.catalogs.find((entry) => entry.server === id));
  let prompt = $state<ExtensionPrompt | null>(null);
  let args = $state<Record<string, string>>({});
  let attached = $state(false);

  async function resource(uri: string): Promise<void> {
    extensions.error = "";
    await extensions.context(id, { uri });
    attached = !extensions.error;
  }
  async function invoke(): Promise<void> {
    if (!prompt) return;
    extensions.error = "";
    await extensions.context(id, { name: prompt.name, args });
    attached = !extensions.error;
    if (attached) prompt = null;
  }
</script>

{#if catalog && (catalog.resources.length || catalog.prompts.length)}
  <details class="st-details">
    <summary><span class="st-block-title">{t("Data and prompts")}</span><Icon name="chevron-down" size={14} class="st-chevron" /></summary>
    <div class="mcp-block">
      {#each catalog.resources as entry (entry.uri)}
        <button class="st-btn st-btn--quiet item" type="button" data-tooltip={entry.description ?? entry.uri} onclick={() => resource(entry.uri)}>{t("Attach resource: {0}", [entry.name])}</button>
      {/each}
      {#each catalog.prompts as entry (entry.name)}
        <button class="st-btn st-btn--quiet item" type="button" data-tooltip={entry.description ?? entry.name} onclick={() => { prompt = entry; args = {}; attached = false; }}>{t("Prompt: {0}", [entry.name])}</button>
      {/each}
      {#if prompt}
        <form onsubmit={(event) => { event.preventDefault(); void invoke(); }}>
          {#each prompt.arguments ?? [] as argument (argument.name)}
            <label class="st-field"><span class="st-label">{argument.name}{argument.required ? " *" : ""}</span><input class="st-input" required={argument.required} value={args[argument.name] ?? ""} oninput={(event) => (args[argument.name] = event.currentTarget.value)} />{#if argument.description}<span class="st-hint">{argument.description}</span>{/if}</label>
          {/each}
          <button class="st-btn" type="submit">{t("Add to message")}</button>
        </form>
      {/if}
      {#if attached}<p class="st-hint" role="status">{t("Context added to the message draft. Close settings to review and send it.")}</p>{/if}
    </div>
  </details>
{/if}

<style>
  form { display: flex; flex-direction: column; align-items: stretch; gap: 10px; }
  .item { justify-content: flex-start; height: auto; min-height: var(--control-h); padding-block: 6px; white-space: normal; overflow-wrap: anywhere; text-align: left; }
</style>
