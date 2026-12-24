<script lang="ts">
  import { onMount } from "svelte";
  import { CONTACT_FIELDS, type Contact, type ContactField } from "../../../../shared/browser-library";
  import { library } from "../../lib/browser-library/api";
  import { problemText } from "../../lib/browser-library/load.svelte";
  import { t } from "../../lib/i18n.svelte";
  import { escapes } from "./escapes";
  import ManyValues from "./ManyValues.svelte";

  interface Props {
    contact: Contact;
    onSaved: () => Promise<void>;
    onCancel: () => void;
  }

  let { contact, onSaved, onCancel }: Props = $props();
  const uid = $props.id();
  // The form starts from the contact once.
  // svelte-ignore state_referenced_locally
  const start = contact;
  let label = $state(start.label);
  let fields = $state<Partial<Record<ContactField, string>>>({ ...start.fields });
  let emails = $state([...start.emails]);
  let phones = $state([...start.phones]);
  let busy = $state(false);
  let error = $state("");
  let first = $state<HTMLInputElement>();

  const names = $derived<Record<ContactField, string>>({
    name: t("Full name"),
    "given-name": t("First name"),
    "family-name": t("Last name"),
    email: t("Email"),
    tel: t("Phone"),
    organization: t("Company"),
    "street-address": t("Street address"),
    "address-line2": t("Apartment, floor"),
    "address-level2": t("City"),
    "address-level1": t("State or region"),
    "postal-code": t("Postal code"),
    country: t("Country"),
  });

  const filled = (values: readonly string[]): string[] => values.map((value) => value.trim()).filter(Boolean);

  async function save(event: SubmitEvent): Promise<void> {
    event.preventDefault();
    busy = true;
    error = "";
    const kept = CONTACT_FIELDS.flatMap((field) => {
      const value = fields[field]?.trim();
      return value ? [[field, value] as const] : [];
    });
    try {
      await library({
        action: "contacts.save",
        contact: { id: contact.id, label: label.trim(), fields: Object.fromEntries(kept), emails: filled(emails), phones: filled(phones) },
      });
      await onSaved();
    } catch (problem) {
      error = problemText(problem);
    } finally {
      busy = false;
    }
  }

  onMount(() => first?.focus());
</script>

<form class="bl-form" aria-label={t("Contact")} onsubmit={save} use:escapes={onCancel}>
  <div class="st-field">
    <label class="st-label" for={`${uid}-label`}>{t("Contact label")}</label>
    <input id={`${uid}-label`} bind:this={first} class="st-input" maxlength="40" autocomplete="off" aria-describedby={`${uid}-label-hint`} bind:value={label} />
    <span class="st-hint" id={`${uid}-label-hint`}>{t("Short and different for each, such as Home or Work.")}</span>
  </div>
  <div class="bl-fields">
    {#each CONTACT_FIELDS as field (field)}
      <div class="st-field">
        <label class="st-label" for={`${uid}-${field}`}>{names[field]}</label>
        <input id={`${uid}-${field}`} class="st-input" maxlength="500" autocomplete="off" type={field === "email" ? "email" : field === "tel" ? "tel" : "text"} bind:value={fields[field]} />
      </div>
    {/each}
  </div>
  <ManyValues legend={t("More emails")} type="email" max={320} bind:values={emails} />
  <ManyValues legend={t("More phones")} type="tel" max={40} bind:values={phones} />
  {#if error}<p class="st-error" role="alert">{error}</p>{/if}
  <div class="bl-actions">
    <button class="st-btn st-btn--quiet" type="button" onclick={onCancel}>{t("Cancel")}</button>
    <button class="st-btn st-btn--primary" type="submit" disabled={busy || !label.trim()}>{busy ? t("Saving…") : t("Save")}</button>
  </div>
</form>
