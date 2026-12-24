<script lang="ts">
  import { onMount } from "svelte";
  import type { Contact } from "../../../../shared/browser-library";
  import { ask, library } from "../../lib/browser-library/api";
  import { Load } from "../../lib/browser-library/load.svelte";
  import { t } from "../../lib/i18n.svelte";
  import Icon from "../Icon.svelte";
  import Confirm from "./Confirm.svelte";
  import ContactEditor from "./ContactEditor.svelte";
  import ListState from "./ListState.svelte";

  let { refresh }: { refresh: () => Promise<void> } = $props();
  const contacts = new Load(() => ask("contacts", { action: "contacts.list" }));
  let editing = $state<Contact>();
  let removing = $state("");

  /** A locked vault refuses every call: the gate then shows its field. */
  async function reload(): Promise<void> {
    await contacts.load();
    if (contacts.error) await refresh();
  }

  /** The first two get the usual labels, which the person may change. */
  function add(): void {
    const taken = new Set((contacts.value ?? []).map((contact) => contact.label.toLowerCase()));
    const label = [t("Home address"), t("Work address")].find((name) => !taken.has(name.toLowerCase())) ?? "";
    editing = { id: crypto.randomUUID(), label, fields: {}, emails: [], phones: [] };
  }

  async function saved(): Promise<void> {
    editing = undefined;
    await reload();
  }

  async function remove(id: string): Promise<void> {
    await contacts.change(() => library({ action: "contacts.delete", id }));
    removing = "";
  }

  onMount(() => void reload());
</script>

<div class="bl-stack">
  <div class="bl-toolbar">
    <p class="st-hint bl-grow">{t("Used to fill forms. These emails and phones are for forms, not for signing in.")}</p>
    {#if !editing}
      <button class="st-btn st-btn--primary" type="button" disabled={contacts.value === undefined} onclick={add}>
        <Icon name="plus" size={14} />{t("Add contact")}
      </button>
    {/if}
  </div>

  {#if editing}
    {#key editing.id}
      <ContactEditor contact={editing} onSaved={saved} onCancel={() => (editing = undefined)} />
    {/key}
  {:else}
    <ListState
      loaded={contacts.value !== undefined}
      error={contacts.error}
      empty={!contacts.value?.length}
      emptyText={t("No contacts yet. Add one so forms can be filled.")}
      onRetry={reload}
    >
      <ul class="bl-frame bl-items">
        {#each contacts.value ?? [] as contact (contact.id)}
          <li class="bl-item">
            <div class="bl-item-head">
              <span class="bl-copy bl-grow">
                <strong>{contact.label}</strong>
                <span>{[contact.fields.name ?? [contact.fields["given-name"], contact.fields["family-name"]].filter(Boolean).join(" "), contact.fields.email, contact.fields.tel].filter(Boolean).join(" · ")}</span>
              </span>
              <button class="st-btn st-btn--quiet st-btn--sm" type="button" onclick={() => (editing = contact)}>{t("Edit entry")}</button>
              <button class="st-icon-btn" type="button" aria-label={t("Remove {0}", [contact.label])} data-tooltip={t("Remove")} onclick={() => (removing = contact.id)}>
                <Icon name="trash" size={14} />
              </button>
            </div>
            {#if removing === contact.id}
              <Confirm question={t("Remove {0}?", [contact.label])} action={t("Remove")} disabled={contacts.busy} onConfirm={() => void remove(contact.id)} onCancel={() => (removing = "")} />
            {/if}
          </li>
        {/each}
      </ul>
    </ListState>
  {/if}
</div>
