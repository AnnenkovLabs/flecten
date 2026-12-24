<script lang="ts">
  import type { SvelteMap } from "svelte/reactivity";
  import type {
    BrowserExtension,
    BrowserLibraryCommand,
    ExtensionOffer,
  } from "../../../../shared/browser-library";
  import { ask, library } from "../../lib/browser-library/api";
  import {
    BROWSERS,
    type Failure,
    failureOf,
    missingMode,
  } from "../../lib/browser-library/extensions";
  import { type Load, problemText } from "../../lib/browser-library/load.svelte";
  import { permissionText } from "../../lib/browser-library/permissions";
  import { t } from "../../lib/i18n.svelte";
  import Confirm from "./Confirm.svelte";
  import { escapes } from "./escapes";
  import OtherBuild from "./OtherBuild.svelte";

  interface Props {
    extension: BrowserExtension;
    list: Load<BrowserExtension[]>;
    failures: SvelteMap<string, Failure>;
  }

  let { extension, list, failures }: Props = $props();
  let busy = $state(false);
  let removing = $state(false);
  let adding = $state.raw<ExtensionOffer>();
  let other = $state("");
  let error = $state("");
  const missing = $derived(missingMode(extension));
  const failure = $derived(failures.get(extension.id));
  const adapted = $derived(extension.builds.some((build) => build.match === "adapted"));
  const added = $derived(extension.builds.filter((build) => build.addedPermissions?.length));
  const pending = $derived(extension.builds.filter((build) => build.pending));

  async function attempt(work: () => Promise<void>): Promise<void> {
    busy = true;
    error = "";
    try {
      await work();
    } catch (problem) {
      error = problemText(problem);
    }
    await list.load();
    busy = false;
  }

  /** Install, pair and update may get one build through and not the other. */
  async function build(command: BrowserLibraryCommand): Promise<void> {
    const reply = await library(command, 5 * 60_000);
    const failed = failureOf(reply, command.action === "extensions.pair" ? command.other : undefined);
    if (failed) failures.set(extension.id, failed);
    else failures.delete(extension.id);
  }

  const toggle = (enabled: boolean) =>
    attempt(async () => void (await library({ action: "extensions.enable", id: extension.id, enabled })));
  const update = () => attempt(() => build({ action: "extensions.update", id: extension.id }));
  const remove = () =>
    attempt(async () => {
      await library({ action: "extensions.remove", id: extension.id });
      failures.delete(extension.id);
    });

  const pair = (from: string) =>
    attempt(async () => {
      await build({ action: "extensions.pair", id: extension.id, other: from });
      adding = undefined;
    });

  /** A certain pair is added at once; otherwise the person chooses. */
  function addBrowser(): void {
    const mine = extension.builds[0];
    if (!mine) return;
    void attempt(async () => {
      const offer = await ask("offer", { action: "extensions.inspect", from: mine.from }, 5 * 60_000);
      const certain = offer.extension.builds.find((build) => build.mode === missing);
      if (certain) await build({ action: "extensions.pair", id: extension.id, other: certain.from });
      else {
        other = "";
        adding = offer;
      }
    });
  }
</script>

<li class="bl-item">
  <div class="bl-item-head">
    {#if extension.icon}<img class="bl-icon" src={extension.icon} alt="" />{:else}<span class="bl-mono" aria-hidden="true">{[...extension.name][0]}</span>{/if}
    <span class="bl-copy bl-grow">
      <strong>{extension.name}</strong>
      <span>{extension.description}</span>
      <span class="bl-marks">
        {#each extension.builds as build (build.mode)}
          <span class="st-badge">{BROWSERS[build.mode]} {build.version}</span>
        {/each}
        {#if adapted}<span class="bl-flag">{t("Adapted, parts may not work")}</span>{/if}
      </span>
    </span>
    <label class="st-switch">
      <input type="checkbox" role="switch" aria-label={t("Use {0}", [extension.name])} checked={extension.enabled} disabled={busy} onchange={(event) => void toggle(event.currentTarget.checked)} />
      <span class="st-switch-track" aria-hidden="true"></span>
    </label>
  </div>

  {#each added as build (build.mode)}
    <p class="bl-flag">{t("New access in {0}: {1}", [BROWSERS[build.mode], build.addedPermissions?.map(permissionText).join("; ")])}</p>
  {/each}
  {#each pending as build (build.mode)}
    <p class="st-hint">{t("Takes effect when {0} starts again.", [BROWSERS[build.mode]])}</p>
  {/each}
  {#if failure}
    {@const again = failure.again}
    <div class="bl-line" role="alert">
      <span class="st-error bl-grow">
        {failure.updating
          ? t("Not updated in {0}: {1}", [BROWSERS[failure.mode], failure.reason])
          : t("Not installed in {0}: {1}", [BROWSERS[failure.mode], failure.reason])}
      </span>
      {#if again}
        <button class="st-btn st-btn--quiet st-btn--sm" type="button" disabled={busy} onclick={() => void attempt(() => build(again))}>{t("Try again")}</button>
      {/if}
    </div>
  {/if}
  {#if error}<p class="st-error" role="alert">{error}</p>{/if}

  {#if adding && missing}
    <div class="bl-offer" role="group" aria-label={t("Add to {0}", [BROWSERS[missing]])} use:escapes={() => (adding = undefined)}>
      <OtherBuild mode={missing} candidates={adding.candidates} adaptable={adding.adaptable} bind:other />
      <div class="bl-actions">
        <button class="st-btn st-btn--quiet st-btn--sm" type="button" onclick={() => (adding = undefined)}>{t("Cancel")}</button>
        <button class="st-btn st-btn--primary st-btn--sm" type="button" disabled={busy || !other.trim()} onclick={() => void pair(other.trim())}>{t("Add to {0}", [BROWSERS[missing]])}</button>
      </div>
    </div>
  {/if}

  {#if removing}
    <Confirm question={t("Remove {0}?", [extension.name])} action={t("Remove")} disabled={busy} onConfirm={() => void remove()} onCancel={() => (removing = false)} />
  {:else}
    <div class="bl-line">
      {#if missing && !adding}
        <button class="st-btn st-btn--quiet st-btn--sm" type="button" disabled={busy} onclick={addBrowser}>{t("Add to {0}", [BROWSERS[missing]])}</button>
      {/if}
      <button class="st-btn st-btn--quiet st-btn--sm" type="button" disabled={busy} onclick={() => void update()}>{t("Update")}</button>
      <button class="st-btn st-btn--quiet st-btn--sm" type="button" disabled={busy} onclick={() => (removing = true)}>{t("Remove")}</button>
    </div>
  {/if}
</li>
