<script lang="ts">
  import { tick, untrack } from "svelte";
  import type { McpServerDetail, McpServerView } from "../../../../../shared/mcp";
  import { t } from "../../../lib/i18n.svelte";
  import { connectionEdit, connectionForm, type ConnectionForm } from "../../../lib/mcp/connection";
  import type { Focus } from "../../../lib/mcp/problems";
  import { attempt } from "../../../lib/mcp/servers.svelte";
  import { extensions } from "../../../lib/settings/extensions.svelte";
  import Icon from "../../Icon.svelte";
  import OwnApp from "./OwnApp.svelte";
  import SecretInput from "./SecretInput.svelte";

  let { server, focus }: { server: McpServerView; focus?: Focus | undefined } = $props();
  const wanted = untrack(() => (focus === "keys" || focus === "clientId" || focus === "address" ? focus : undefined));
  let open = $state(Boolean(wanted));
  let root = $state<HTMLElement>();
  let detail = $state.raw<McpServerDetail | null>(null);
  let form = $state<ConnectionForm | null>(null);
  let busy = $state(false);
  let error = $state("");
  let focused = false;
  const remote = $derived(server.kind === "remote");
  const edit = $derived(detail && form ? connectionEdit(detail, server, form) : {});
  const changed = $derived(Object.keys(edit).length > 0);

  async function load(): Promise<void> {
    try {
      const response = await extensions.mcpRequest({ type: "mcp.detail", id: server.id });
      detail = response.mcpDetail ?? null;
      form = detail && connectionForm(detail, server);
      error = "";
    } catch (failure) {
      error = failure instanceof Error ? failure.message : String(failure);
      return;
    }
    if (!wanted || focused) return;
    focused = true;
    await tick();
    const target = root?.querySelector<HTMLElement>(`[data-mcp-focus="${wanted}"]`);
    target?.focus({ preventScroll: true });
    target?.scrollIntoView({ block: "center" });
  }

  $effect(() => {
    if (open) untrack(() => void (detail ?? load()));
  });

  async function save(): Promise<void> {
    busy = true;
    error = await attempt({ type: "mcp.edit", id: server.id, edit });
    if (!error) {
      extensions.signInWhenAsked(server.id);
      await load();
    }
    busy = false;
  }
</script>

<details class="st-details" bind:open bind:this={root}>
  <summary><span class="st-block-title">{t("Connection")}</span><Icon name="chevron-down" size={14} class="st-chevron" /></summary>
  {#if form && detail}
    <form class="mcp-block" onsubmit={(event) => { event.preventDefault(); void save(); }}>
      {#if remote}
        <label class="st-field"><span class="st-label">{t("Address")}</span><input class="st-input" data-mcp-focus="address" type="url" required bind:value={form.url} spellcheck="false" /></label>
      {:else}
        <label class="st-field"><span class="st-label">{t("Command")}</span><input class="st-input" data-mcp-focus="address" required bind:value={form.command} spellcheck="false" /></label>
        <label class="st-field"><span class="st-label">{t("Arguments, one per line")}</span><textarea class="st-textarea" rows="3" bind:value={form.args} spellcheck="false"></textarea></label>
      {/if}

      <div class="st-field">
        <span class="st-label">{t("Saved keys")}</span>
        {#each form.saved as entry, index (entry.name)}
          <div class="mcp-input-row">
            <code class="key" class:is-removed={entry.action === "remove"}>{entry.name}</code>
            {#if entry.action === "replace"}<SecretInput bind:value={entry.value} aria-label={entry.name} />{/if}
            <span class="mcp-row-end">
              {#if entry.action === "keep"}
                <button class="st-btn st-btn--quiet" type="button" data-mcp-focus={index === 0 ? "keys" : undefined} onclick={() => (entry.action = "replace")}>{t("Replace")}</button>
                <button class="st-btn st-btn--quiet" type="button" onclick={() => (entry.action = "remove")}>{t("Remove")}</button>
              {:else}
                <button class="st-btn st-btn--quiet" type="button" onclick={() => { entry.action = "keep"; entry.value = ""; }}>{t("Cancel")}</button>
              {/if}
            </span>
          </div>
        {/each}
        {#each form.added as entry, index (index)}
          <div class="mcp-input-row">
            <input class="st-input" bind:value={entry.name} placeholder={remote ? "Authorization" : "API_KEY"} aria-label={t("Key name")} required spellcheck="false" />
            <SecretInput bind:value={entry.value} aria-label={t("Value")} placeholder={t("Value")} required />
            <button class="st-icon-btn" type="button" aria-label={t("Remove")} onclick={() => form?.added.splice(index, 1)}><Icon name="x" size={14} /></button>
          </div>
        {/each}
        <button class="mcp-link add-key" type="button" data-mcp-focus={form.saved.length ? undefined : "keys"} onclick={() => form?.added.push({ name: "", value: "" })}><Icon name="plus" size={13} />{t("Add key")}</button>
      </div>

      {#if remote}<OwnApp {detail} {form} needed={server.problem?.kind === "client_id"} />{/if}
      <label class="st-field"><span class="st-label">{t("Waiting time in seconds")}</span><input class="st-input st-input--number" type="number" min="1" max="300" step="1" required bind:value={form.seconds} /></label>
      <label class="st-switch">
        <span class="st-switch-copy"><strong>{t("Read-only")}</strong><span>{t("Tools that change something are blocked.")}</span></span>
        <input type="checkbox" bind:checked={form.readOnly} />
        <span class="st-switch-track" aria-hidden="true"></span>
      </label>
      {#if error}<span class="st-error" role="alert">{error}</span>{/if}
      {#if changed}
        <div class="mcp-actions mcp-end">
          <button class="st-btn st-btn--primary" type="submit" disabled={busy}>{busy ? t("Connecting…") : t("Save and reconnect")}</button>
        </div>
      {/if}
    </form>
  {:else if error}
    <div class="mcp-block"><span class="st-error" role="alert">{error}</span></div>
  {/if}
</details>

<style>
  .key { flex: 1; min-width: 0; color: var(--text-2); font-size: 12px; overflow-wrap: anywhere; }
  .key.is-removed { color: var(--muted); text-decoration: line-through; }
  .add-key { align-self: flex-start; gap: 6px; }
</style>
