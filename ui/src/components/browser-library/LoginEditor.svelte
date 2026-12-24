<script lang="ts">
  import { onMount } from "svelte";
  import type { BrowserProfile, LoginItem, LoginUse } from "../../../../shared/browser-library";
  import { ask, library } from "../../lib/browser-library/api";
  import { problemText } from "../../lib/browser-library/load.svelte";
  import { draftOf, linesOf, profileChoices, usesOf } from "../../lib/browser-library/logins";
  import { t } from "../../lib/i18n.svelte";
  import Select from "../controls/Select.svelte";
  import Icon from "../Icon.svelte";
  import { escapes } from "./escapes";
  import PasswordGenerator from "./PasswordGenerator.svelte";

  interface Props {
    /** Absent adds a new one. */
    login?: LoginItem | undefined;
    profiles: readonly BrowserProfile[];
    onSaved: (id: string) => Promise<void>;
    onCancel: () => void;
  }

  let { login, profiles, onSaved, onCancel }: Props = $props();
  const uid = $props.id();
  // The form starts from the login once; a reload behind it must not overwrite what is typed.
  // svelte-ignore state_referenced_locally
  const start = draftOf(login);
  let title = $state(start.title);
  let username = $state(start.username);
  let sites = $state(start.sites.join("\n"));
  let use = $state<LoginUse>(start.use);
  let profile = $state(start.profile ?? "");
  let password = $state("");
  let visible = $state(false);
  let generating = $state(false);
  let code = $state("");
  let dropCode = $state(false);
  let notes = $state("");
  /** What the stored notes are; until known they are left as they are. */
  // svelte-ignore state_referenced_locally
  let stored = $state<string | undefined>(login?.hasNotes ? undefined : "");
  let busy = $state(false);
  let error = $state("");
  let first = $state<HTMLInputElement>();

  const uses = $derived(usesOf());
  const ready = $derived(Boolean(title.trim() || sites.trim()));

  async function save(event: SubmitEvent): Promise<void> {
    event.preventDefault();
    busy = true;
    error = "";
    const id = login?.id;
    const { profile: _, ...kept } = start;
    const draft = {
      ...kept,
      title: title.trim(),
      username: username.trim(),
      sites: linesOf(sites),
      use,
      ...(profile ? { profile } : {}),
      ...(password ? { password } : {}),
      ...(code.trim() ? { code: code.trim() } : dropCode ? { code: "" } : {}),
      ...(stored !== undefined && notes !== stored ? { notes } : {}),
    };
    try {
      const reply = await library({ action: "logins.save", login: draft });
      await onSaved(reply.login?.id ?? id ?? "");
    } catch (problem) {
      error = problemText(problem);
    } finally {
      busy = false;
    }
  }

  async function loadNotes(id: string): Promise<void> {
    try {
      const value = (await ask("secret", { action: "logins.reveal", id, what: "notes" })).value;
      notes = value;
      stored = value;
    } catch (problem) {
      error = problemText(problem);
    }
  }

  onMount(() => {
    first?.focus();
    if (login?.hasNotes) void loadNotes(login.id);
  });
</script>

<form class="bl-form" aria-label={login ? t("Edit login") : t("New login")} onsubmit={save} use:escapes={onCancel}>
  <div class="st-field">
    <label class="st-label" for={`${uid}-title`}>{t("Login title")}</label>
    <input id={`${uid}-title`} bind:this={first} class="st-input" maxlength="200" autocomplete="off" bind:value={title} />
  </div>
  <div class="st-field">
    <label class="st-label" for={`${uid}-user`}>{t("Username")}</label>
    <input id={`${uid}-user`} class="st-input" maxlength="500" autocomplete="off" spellcheck="false" bind:value={username} />
  </div>
  <div class="st-field">
    <label class="st-label" for={`${uid}-password`}>{t("Password")}</label>
    <div class="bl-line">
      <input id={`${uid}-password`} class="st-input bl-secret bl-grow" type={visible ? "text" : "password"} maxlength="5000" autocomplete="new-password" spellcheck="false" placeholder={login?.hasPassword ? t("Leave empty to keep it") : ""} bind:value={password} />
      <button class="st-icon-btn" type="button" aria-pressed={visible} aria-label={visible ? t("Hide password") : t("Show password")} onclick={() => (visible = !visible)}>
        <Icon name={visible ? "eye-off" : "eye"} size={14} />
      </button>
      <button class="st-btn st-btn--quiet" type="button" aria-expanded={generating} onclick={() => (generating = !generating)}>{t("Generate")}</button>
    </div>
    {#if generating}
      <PasswordGenerator onPassword={(value) => { password = value; visible = true; }} />
    {/if}
  </div>
  <div class="st-field">
    <label class="st-label" for={`${uid}-sites`}>{t("Sites")}</label>
    <textarea id={`${uid}-sites`} class="st-textarea" rows="2" spellcheck="false" aria-describedby={`${uid}-sites-hint`} bind:value={sites}></textarea>
    <span class="st-hint" id={`${uid}-sites-hint`}>{t("One address per line.")}</span>
  </div>
  <div class="st-field">
    <label class="st-label" for={`${uid}-code`}>{t("Key for one-time codes")}</label>
    <div class="bl-line">
      <input id={`${uid}-code`} class="st-input bl-grow" maxlength="5000" autocomplete="off" spellcheck="false" placeholder={login?.hasCode && !dropCode ? t("Leave empty to keep it") : t("The key or otpauth address the site shows")} bind:value={code} />
      {#if login?.hasCode}
        <button class="st-btn st-btn--quiet" type="button" aria-pressed={dropCode} onclick={() => { dropCode = !dropCode; code = ""; }}>{dropCode ? t("Keep the code") : t("Remove code")}</button>
      {/if}
    </div>
  </div>
  <div class="st-field">
    <label class="st-label" for={`${uid}-notes`}>{t("Notes")}</label>
    <textarea id={`${uid}-notes`} class="st-textarea" rows="3" maxlength="20000" disabled={stored === undefined} bind:value={notes}></textarea>
  </div>
  {#if profiles.length > 1}
    <div class="st-field">
      <span class="st-label">{t("Browser profile")}</span>
      <Select class="st-input" aria-label={t("Browser profile")} bind:value={profile} options={profileChoices(profiles)} />
    </div>
  {/if}
  <div class="st-field">
    <span class="st-label">{t("The agent may use it")}</span>
    <Select class="st-input" aria-label={t("The agent may use it")} bind:value={use} options={uses} />
  </div>
  {#if error}<p class="st-error" role="alert">{error}</p>{/if}
  <div class="bl-actions">
    <button class="st-btn st-btn--quiet" type="button" onclick={onCancel}>{t("Cancel")}</button>
    <button class="st-btn st-btn--primary" type="submit" disabled={busy || !ready}>{busy ? t("Saving…") : t("Save")}</button>
  </div>
</form>
