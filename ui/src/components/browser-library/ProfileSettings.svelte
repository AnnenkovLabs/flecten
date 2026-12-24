<script lang="ts">
  import { onMount } from "svelte";
  import type { BrowserProfile } from "../../../../shared/browser-library";
  import { library } from "../../lib/browser-library/api";
  import { type Load, problemText } from "../../lib/browser-library/load.svelte";
  import { profileName } from "../../lib/browser-library/logins";
  import { formatNumber } from "../../lib/format";
  import { t } from "../../lib/i18n.svelte";
  import SettingsRow from "../settings/SettingsRow.svelte";
  import Confirm from "./Confirm.svelte";
  import { escapes } from "./escapes";
  import ListState from "./ListState.svelte";

  let { profiles, onDeleted }: { profiles: Load<BrowserProfile[]>; onDeleted: () => void } = $props();
  const uid = $props.id();
  /** `id` is absent for a new one. */
  let naming = $state<{ id?: string; name: string }>();
  let deleting = $state("");
  let busy = $state(false);
  /** Why the name was refused, shown at the field. */
  let refused = $state("");

  const list = $derived(profiles.value ?? []);
  /** Until there is a second one, the main one is not worth naming. */
  const shown = $derived(list.length > 1 ? list : []);

  function name(next: typeof naming): void {
    naming = next;
    refused = "";
  }

  async function save(event: SubmitEvent): Promise<void> {
    event.preventDefault();
    if (!naming) return;
    const { id } = naming;
    const command = { action: "profiles.save" as const, name: naming.name.trim(), ...(id ? { id } : {}) };
    busy = true;
    refused = "";
    try {
      await library(command);
      name(undefined);
      await profiles.load();
    } catch (problem) {
      refused = problemText(problem);
    } finally {
      busy = false;
    }
  }

  async function remove(id: string): Promise<void> {
    if (await profiles.change(() => library({ action: "profiles.delete", id }))) onDeleted();
    deleting = "";
  }

  onMount(() => void profiles.load());
</script>

<div class="st-group">
  <h3 class="st-group-title">{t("Profiles")}</h3>
  <ListState loaded={profiles.value !== undefined} error={profiles.error} onRetry={() => void profiles.load()}>
    <div class="st-card">
      <SettingsRow title={t("Profiles keep sign-ins apart, so two accounts of one site can both stay signed in.")}>
        <button class="st-btn st-btn--quiet st-btn--sm" type="button" onclick={() => name({ name: "" })}>{t("Add profile")}</button>
      </SettingsRow>
      {#each shown as profile (profile.id)}
        <SettingsRow title={profileName(profile)} description={t("Sites signed in: {0}", [formatNumber(profile.sites)])}>
          {#if profile.name}
            <button class="st-btn st-btn--quiet st-btn--sm" type="button" aria-label={t("Rename {0}", [profile.name])} onclick={() => name({ id: profile.id, name: profile.name })}>{t("Rename")}</button>
            <button class="st-btn st-btn--quiet st-btn--sm" type="button" aria-label={t("Delete {0}", [profile.name])} onclick={() => (deleting = profile.id)}>{t("Delete")}</button>
          {/if}
        </SettingsRow>
        {#if deleting === profile.id}
          <div class="bl-pad">
            <Confirm question={t("Delete {0}? This signs out of everything in this profile. The passwords are kept.", [profile.name])} action={t("Delete")} disabled={profiles.busy} onConfirm={() => void remove(profile.id)} onCancel={() => (deleting = "")} />
          </div>
        {/if}
      {/each}
      {#if naming}
        <form class="bl-line bl-pad" onsubmit={save} use:escapes={() => name(undefined)}>
          <label class="st-label" for={uid}>{t("Profile name")}</label>
          <!-- The field appears on the person's click and takes the keyboard. -->
          <!-- svelte-ignore a11y_autofocus -->
          <input id={uid} class="st-input bl-grow" maxlength="40" autocomplete="off" autofocus aria-invalid={refused ? "true" : undefined} aria-describedby={refused ? `${uid}-refused` : undefined} bind:value={naming.name} />
          <button class="st-btn st-btn--quiet" type="button" onclick={() => name(undefined)}>{t("Cancel")}</button>
          <button class="st-btn st-btn--primary" type="submit" disabled={busy || !naming.name.trim()}>{t("Save")}</button>
          {#if refused}<p class="st-error bl-whole" id={`${uid}-refused`} role="alert">{refused}</p>{/if}
        </form>
      {/if}
    </div>
  </ListState>
</div>
