<script lang="ts">
  import { onMount } from "svelte";
  import type {
    BrowserProfile,
    LoginDraft,
    LoginItem,
    LoginUse,
  } from "../../../../shared/browser-library";
  import { ask, library } from "../../lib/browser-library/api";
  import { problemText } from "../../lib/browser-library/load.svelte";
  import { draftOf, monogram, profileChoices, usesOf } from "../../lib/browser-library/logins";
  import { formatNumber } from "../../lib/format";
  import { t } from "../../lib/i18n.svelte";
  import Select from "../controls/Select.svelte";
  import CopyButton from "../CopyButton.svelte";
  import Icon from "../Icon.svelte";
  import SettingsRow from "../settings/SettingsRow.svelte";
  import Confirm from "./Confirm.svelte";
  import LoginCode from "./LoginCode.svelte";
  import PreviousPasswords from "./PreviousPasswords.svelte";

  interface Props {
    login: LoginItem;
    profiles: readonly BrowserProfile[];
    onEdit: () => void;
    onChanged: () => Promise<void>;
    onDeleted: () => Promise<void>;
    /** A call failed, perhaps because the vault locked meanwhile. */
    onFail: () => void;
  }

  let { login, profiles, onEdit, onChanged, onDeleted, onFail }: Props = $props();
  /** Both live only as long as this login is on screen. */
  let shown = $state("");
  let notes = $state<string>();
  let deleting = $state(false);
  let busy = $state(false);
  let error = $state("");
  const uses = $derived(usesOf());

  async function attempt(work: () => Promise<void>): Promise<void> {
    busy = true;
    error = "";
    try {
      await work();
    } catch (problem) {
      error = problemText(problem);
      onFail();
    } finally {
      busy = false;
    }
  }

  const reveal = async (what: "password" | "notes"): Promise<string> =>
    (await ask("secret", { action: "logins.reveal", id: login.id, what })).value;

  function show(): void {
    if (shown) shown = "";
    else void attempt(async () => void (shown = await reveal("password")));
  }

  function change(draft: LoginDraft): void {
    void attempt(async () => {
      await library({ action: "logins.save", login: draft });
      await onChanged();
    });
  }

  const setUse = (use: LoginUse): void => change({ ...draftOf(login), use });

  function setProfile(profile: string): void {
    const { profile: _, ...draft } = draftOf(login);
    change(profile ? { ...draft, profile } : draft);
  }

  function remove(): void {
    void attempt(async () => {
      await library({ action: "logins.delete", ids: [login.id] });
      await onDeleted();
    });
  }

  onMount(() => {
    if (login.hasNotes) void attempt(async () => void (notes = await reveal("notes")));
  });
</script>

<header class="bl-head">
  <span class="bl-mono" aria-hidden="true">{monogram(login)}</span>
  <h3>{login.title || login.sites[0]}</h3>
  <button class="st-btn st-btn--quiet st-btn--sm" type="button" onclick={onEdit}>{t("Edit entry")}</button>
</header>

{#if error}<p class="st-error" role="alert">{error}</p>{/if}

<div class="bl-rows">
  <SettingsRow title={t("Username")}>
    <span class="bl-value">{login.username || t("None")}</span>
    {#if login.username}<CopyButton text={login.username} label={t("Copy username")} />{/if}
  </SettingsRow>

  {#if login.hasPassword}
    <SettingsRow title={t("Password")}>
      <span class="bl-value" class:bl-secret={shown} class:bl-dots={!shown}>{shown || "••••••••••"}</span>
      <button class="st-icon-btn" type="button" aria-pressed={Boolean(shown)} aria-label={shown ? t("Hide password") : t("Show password")} data-tooltip={shown ? t("Hide password") : t("Show password")} disabled={busy} onclick={show}>
        <Icon name={shown ? "eye-off" : "eye"} size={14} />
      </button>
      <CopyButton secret text={() => reveal("password")} label={t("Copy password")} />
    </SettingsRow>
  {/if}

  {#if login.hasCode}
    <SettingsRow title={t("One-time code")}><LoginCode id={login.id} {onFail} /></SettingsRow>
  {/if}

  {#if login.passkeys}
    <SettingsRow title={t("Passkeys")}><span class="bl-value">{t("Passkeys saved: {0}", [formatNumber(login.passkeys)])}</span></SettingsRow>
  {/if}

  <SettingsRow title={t("Sites")} stacked>
    <span class="bl-value">{login.sites.join("\n") || t("None")}</span>
  </SettingsRow>

  {#if login.weak || login.reused}
    <div class="st-row bl-warning">
      <Icon name="info" size={14} />
      <span>
        {#if login.weak}{t("This password is easy to guess.")}{/if}
        {#if login.reused}{t("Another login uses the same password.")}{/if}
      </span>
    </div>
  {/if}

  {#if login.hasNotes}
    <SettingsRow title={t("Notes")} stacked>
      <span class="bl-value">{notes ?? t("Loading…")}</span>
    </SettingsRow>
  {/if}

  {#if login.hasPrevious}<PreviousPasswords id={login.id} {onFail} />{/if}

  {#if profiles.length > 1}
    <SettingsRow title={t("Browser profile")}>
      <Select class="st-input bl-use" aria-label={t("Browser profile")} value={login.profile ?? ""} options={profileChoices(profiles)} disabled={busy} onchange={setProfile} />
    </SettingsRow>
  {/if}

  <SettingsRow title={t("The agent may use it")}>
    <Select class="st-input bl-use" aria-label={t("The agent may use it")} value={login.use} options={uses} disabled={busy} onchange={setUse} />
  </SettingsRow>
</div>

{#if deleting}
  <Confirm question={t("Delete this login? Its password cannot be brought back.")} action={t("Delete")} disabled={busy} onConfirm={remove} onCancel={() => (deleting = false)} />
{:else}
  <button class="st-btn st-btn--danger st-btn--sm bl-start" type="button" onclick={() => (deleting = true)}>{t("Delete login")}</button>
{/if}
