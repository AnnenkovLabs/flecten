<script lang="ts">
  import { onMount, untrack } from "svelte";
  import type { McpDraft } from "../../../../../shared/mcp";
  import { openExternal } from "../../../lib/desktop";
  import { countLabel } from "../../../lib/format";
  import { t } from "../../../lib/i18n.svelte";
  import { add } from "../../../lib/mcp/add.svelte";
  import { complete, draftEdit, draftTarget, fieldGroups, initialValues } from "../../../lib/mcp/draft";
  import { ourDescription, ourField } from "../../../lib/mcp/popular";
  import { program, serverStatus, type Fix } from "../../../lib/mcp/problems";
  import { attempt, nav, runFix, waitingSignIn } from "../../../lib/mcp/servers.svelte";
  import { extensions } from "../../../lib/settings/extensions.svelte";
  import Icon from "../../Icon.svelte";
  import DraftFields from "./DraftFields.svelte";
  import ServerIcon from "./ServerIcon.svelte";
  import ServerStatus from "./ServerStatus.svelte";

  interface Props {
    draft: McpDraft;
    autoConnect?: boolean;
    onDone: (id: string) => void;
    /** Shown once saved, to move on without waiting for the connection. */
    onSkip?: (() => void) | undefined;
  }
  let { draft, autoConnect = false, onDone, onSkip }: Props = $props();

  // The card is re-created for another server, so the initial values are the right ones.
  let name = $state(untrack(() => draft.name));
  const values = $state(untrack(() => initialValues(draft.fields)));
  // For the screen only: what gets saved keeps the original texts.
  const fields = $derived(draft.fields.map((field) => ourField(draft.id, field)));
  const groups = $derived(fieldGroups(fields));
  let changeGiven = $state(false);
  let id = $state("");
  let sent = $state("");
  let busy = $state(false);
  let error = $state("");
  let form = $state<HTMLFormElement>();

  const server = $derived(extensions.mcp?.servers.find((entry) => entry.id === id));
  const status = $derived(server ? serverStatus(server, waitingSignIn(server.id)) : undefined);
  const changed = $derived(JSON.stringify([name, values]) !== sent);
  const target = $derived(draftTarget({ ...draft, fields }, values));
  const missing = $derived(draft.missing ? program(draft.missing) : undefined);
  const ready = $derived(!busy && !draft.missing && name.trim() !== "" && complete(draft, values));

  async function submit(): Promise<void> {
    if (!ready) return;
    busy = true;
    sent = JSON.stringify([name, values]);
    if (id) {
      error = await attempt({ type: "mcp.edit", id, edit: draftEdit(draft, values, name.trim()) });
      if (!error) extensions.signInWhenAsked(id);
    } else {
      try {
        const given = Object.fromEntries(Object.entries(values).filter(([, value]) => value !== ""));
        const response = await extensions.mcpRequest(
          { type: "mcp.add", draft: { ...draft, name: name.trim() }, values: given },
          120_000,
        );
        id = response.id ?? "";
        error = "";
        if (id) extensions.signInWhenAsked(id);
        // The catalog behind the card now says "Added".
        void add.loadHome();
      } catch (failure) {
        error = failure instanceof Error ? failure.message : String(failure);
      }
    }
    busy = false;
  }

  onMount(() => {
    if (autoConnect) void submit();
  });

  $effect(() => {
    if (server?.state === "ready" && !busy && !changed) untrack(() => onDone(server.id));
  });

  function fix(next: Fix): void {
    // A rejected key is corrected right here when this card has the field for it.
    if (next.kind === "open" && next.focus === "keys" && draft.fields.some((field) => field.secret)) {
      changeGiven = true;
      requestAnimationFrame(() => form?.querySelector<HTMLInputElement>('input[type="password"]')?.select());
    } else if (server) void runFix(server, next);
  }
</script>

<form
  class="st-card"
  bind:this={form}
  onsubmit={(event) => {
    event.preventDefault();
    void submit();
  }}
>
  <div class="mcp-row">
    <ServerIcon id={draft.publisher ? undefined : draft.id} {name} address={draft.server.kind === "remote" ? draft.server.url : undefined} src={server?.icon ?? draft.icon} />
    <input class="st-input name" aria-label={t("Name")} bind:value={name} maxlength="256" />
  </div>

  <div class="mcp-block">
    <span class="mcp-name">{target.kind === "remote" ? t("Connects to {0}", [target.text]) : t("Runs on this computer")}</span>
    {#if target.kind === "local"}
      <code class="mcp-code">{target.text}</code>
      <span class="st-hint">{t("The program runs with the rights of your account.")}</span>
    {/if}
    {#if draft.description}<span class="mcp-sub">{ourDescription(draft.id, draft.description)}</span>{/if}
    {#if missing}
      <div class="mcp-actions" role="status">
        <span class="mcp-status is-warn mcp-grow"><Icon name="info" size={13} />{t("{0} is not installed", [missing.name])}</span>
        {#if missing.url}
          {@const url = missing.url}
          <button class="mcp-link" type="button" onclick={() => openExternal(url)}>{t("How to install")}<Icon name="arrow-up-right" size={12} /></button>
        {/if}
        <button class="st-btn st-btn--quiet" type="button" onclick={() => add.recheck(draft)}>{t("Check again")}</button>
      </div>
    {/if}
  </div>

  {#if draft.fields.length}
    <div class="mcp-block">
      <DraftFields fields={groups.needed} {values} />
      {#if groups.given.length}
        {#if changeGiven}
          <DraftFields fields={groups.given} {values} />
        {:else}
          <div class="mcp-actions">
            <span class="st-hint mcp-grow">{t("{0} from the config", [countLabel(groups.given.length, "value")])}</span>
            <button class="st-btn st-btn--quiet" type="button" onclick={() => (changeGiven = true)}>{t("Change")}</button>
          </div>
        {/if}
      {/if}
      {#if groups.optional.length}
        <details>
          <summary class="mcp-link">{t("Optional settings ({0})", [groups.optional.length])}<Icon name="chevron-down" size={13} /></summary>
          <div class="optional"><DraftFields fields={groups.optional} {values} /></div>
        </details>
      {/if}
    </div>
  {/if}

  <div class="mcp-block">
    {#if error}<span class="st-error" role="alert">{error}</span>{/if}
    <div class="mcp-actions mcp-end">
      {#if draft.added && !id}
        {@const added = draft.added}
        <span class="st-hint mcp-grow">{t("This server is already added.")}</span>
        <button class="st-btn st-btn--quiet" type="button" onclick={() => nav.go({ view: "server", id: added })}>{t("Open")}</button>
      {/if}
      {#if status}
        <ServerStatus {status} />
        {#if status.fix && !changed}
          {@const next = status.fix}
          <button class="st-btn" type="button" onclick={() => fix(next)}>{next.label}</button>
        {/if}
      {/if}
      {#if id && onSkip}<button class="st-btn st-btn--quiet" type="button" onclick={onSkip}>{t("Next")}</button>{/if}
      {#if !id || (changed && server?.state !== "connecting")}
        <button class="st-btn st-btn--primary" type="submit" disabled={!ready}>{busy ? t("Connecting…") : t("Connect service")}</button>
      {/if}
    </div>
  </div>
</form>

<style>
  .name { flex: 1; min-width: 0; font-weight: 500; }
  summary { list-style: none; cursor: pointer; width: fit-content; }
  summary::-webkit-details-marker { display: none; }
  details[open] summary :global(svg) { rotate: 180deg; }
  .optional { display: flex; flex-direction: column; gap: 10px; padding-top: 6px; }
</style>
