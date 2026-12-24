<script lang="ts">
  import { onMount, tick } from "svelte";
  import type { BrowserProfile } from "../../../../shared/browser-library";
  import { ask } from "../../lib/browser-library/api";
  import { Load } from "../../lib/browser-library/load.svelte";
  import { filterLogins, needsAttention } from "../../lib/browser-library/logins";
  import { BrowserStore } from "../../lib/browser/store.svelte";
  import { formatNumber } from "../../lib/format";
  import { t } from "../../lib/i18n.svelte";
  import BrowserLogins from "../browser/BrowserLogins.svelte";
  import Icon from "../Icon.svelte";
  import SettingsSearch from "../settings/SettingsSearch.svelte";
  import ListState from "./ListState.svelte";
  import LoginDetail from "./LoginDetail.svelte";
  import LoginEditor from "./LoginEditor.svelte";
  import LoginList from "./LoginList.svelte";

  interface Props {
    refresh: () => Promise<void>;
    profiles: readonly BrowserProfile[];
  }

  let { refresh, profiles }: Props = $props();
  const logins = new Load(() => ask("logins", { action: "logins.list" }));
  /** The import dialog only sends commands through it. */
  const imports = new BrowserStore();
  let find = $state("");
  let attention = $state(false);
  let selected = $state("");
  let editing = $state<"add" | "edit">();
  let importing = $state(false);
  let list = $state<ReturnType<typeof LoginList>>();
  let root = $state<HTMLDivElement>();

  const all = $derived(logins.value ?? []);
  const flagged = $derived(all.filter(needsAttention).length);
  const shown = $derived(filterLogins(all, find, attention));
  const login = $derived(all.find((entry) => entry.id === selected));
  const open = $derived(Boolean(login) || editing === "add");

  async function select(id: string): Promise<void> {
    selected = id;
    editing = undefined;
    await tick();
    // In a narrow window the detail takes the list's place, and the keyboard follows it.
    root?.querySelector<HTMLElement>(".bl-back")?.focus();
  }

  async function back(): Promise<void> {
    const from = selected;
    selected = "";
    editing = undefined;
    await tick();
    list?.focus(from);
  }

  /** A locked vault refuses every call: the gate then shows its field. */
  async function reload(): Promise<void> {
    await logins.load();
    if (logins.error) await refresh();
  }

  async function saved(id: string): Promise<void> {
    editing = undefined;
    selected = id;
    await reload();
  }

  onMount(() => void reload());
</script>

<div class="bl-stack" bind:this={root}>
  <div class="bl-toolbar">
    <SettingsSearch class="bl-grow" bind:value={find} label={t("Search logins")} />
    {#if flagged || attention}
      <button class="st-chip" class:is-on={attention} type="button" aria-pressed={attention} onclick={() => (attention = !attention)}>
        {t("Needs attention")} <span class="bl-count">{formatNumber(flagged)}</span>
      </button>
    {/if}
    <button class="st-btn st-btn--quiet" type="button" onclick={() => (importing = true)}>{t("Import from a browser")}</button>
    <button class="st-btn st-btn--primary" type="button" onclick={() => { selected = ""; editing = "add"; }}>
      <Icon name="plus" size={14} />{t("Add")}
    </button>
  </div>

  <ListState loaded={logins.value !== undefined} error={logins.error} onRetry={reload}>
    {#if !all.length && !editing}
      <p class="st-empty" role="status">{t("No logins yet. Add one, or import them from a browser you already use.")}</p>
    {:else}
      <div class="bl-frame bl-split" class:is-open={open}>
        <div class="bl-master">
          {#if shown.length}
            <LoginList bind:this={list} logins={shown} {selected} onSelect={select} />
          {:else}
            <p class="st-empty" role="status">{t("No login matches.")}</p>
          {/if}
        </div>
        <div class="bl-detail">
          {#if open}
            <button class="st-btn st-btn--quiet st-btn--sm bl-back" type="button" onclick={back}>
              <Icon name="back" size={14} />{t("All logins")}
            </button>
          {/if}
          {#if editing}
            <LoginEditor {profiles} login={editing === "edit" ? login : undefined} onSaved={saved} onCancel={() => (editing = undefined)} />
          {:else if login}
            {#key `${login.id}:${login.changedAt}`}
              <LoginDetail {login} {profiles} onEdit={() => (editing = "edit")} onChanged={reload} onDeleted={async () => { selected = ""; await reload(); }} onFail={refresh} />
            {/key}
          {:else}
            <p class="st-empty">{t("Choose a login to see it.")}</p>
          {/if}
        </div>
      </div>
    {/if}
  </ListState>
</div>

{#if importing}
  <BrowserLogins
    store={imports}
    onClose={() => {
      importing = false;
      void reload();
    }}
  />
{/if}
