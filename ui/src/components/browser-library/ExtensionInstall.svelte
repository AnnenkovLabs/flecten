<script lang="ts">
  import type { BrowserLibraryReply, ExtensionOffer } from "../../../../shared/browser-library";
  import { library } from "../../lib/browser-library/api";
  import {
    BROWSERS,
    installPlan,
    modesOf,
    permissionGroups,
    type Target,
  } from "../../lib/browser-library/extensions";
  import { problemText } from "../../lib/browser-library/load.svelte";
  import { t } from "../../lib/i18n.svelte";
  import { radioKeydown } from "../../lib/settings/navigation";
  import { escapes } from "./escapes";
  import OtherBuild from "./OtherBuild.svelte";
  import "../settings/web-search-settings.css";

  interface Props {
    from: string;
    offer: ExtensionOffer;
    /** `other` is what was asked for where the offer had no build or the build may fail. */
    onDone: (reply: BrowserLibraryReply, other?: string) => Promise<void>;
    onCancel: () => void;
  }

  let { from, offer, onDone, onCancel }: Props = $props();
  let target = $state<Target>("both");
  let other = $state("");
  let busy = $state(false);
  let error = $state("");
  const extension = $derived(offer.extension);
  const plan = $derived(installPlan(offer, target, other));
  /** A browser of the choice that the offer holds no build for. */
  const missing = $derived(
    modesOf(target).find((mode) => !extension.builds.some((build) => build.mode === mode)),
  );
  const targets = $derived<{ value: Target; label: string }[]>([
    { value: "both", label: t("Both") },
    { value: "devtools", label: BROWSERS.devtools },
    { value: "browse", label: BROWSERS.browse },
  ]);

  async function install(): Promise<void> {
    if (!plan) return;
    busy = true;
    error = "";
    try {
      const reply = await library({ action: "extensions.install", from, ...plan }, 5 * 60_000);
      const lost = reply.failedBuild?.mode;
      await onDone(reply, plan.other ?? extension.builds.find((build) => build.mode === lost)?.from);
    } catch (problem) {
      error = problemText(problem);
    } finally {
      busy = false;
    }
  }
</script>

<div class="bl-frame bl-offer" role="group" aria-label={extension.name} use:escapes={onCancel}>
  <div class="bl-head">
    {#if extension.icon}<img class="bl-icon" src={extension.icon} alt="" />{/if}
    <h3>{extension.name}</h3>
    <span class="st-hint">{extension.builds[0]?.version}</span>
  </div>
  {#if extension.description}<p class="st-hint">{extension.description}</p>{/if}

  {#each permissionGroups(extension.builds) as group (group.modes.join())}
    <div class="bl-access">
      <span class="st-label">
        {t("What it may do in {0}", [group.modes.map((mode) => BROWSERS[mode]).join(", ")])}
      </span>
      {#if group.permissions.length}
        <ul>
          {#each group.permissions as permission (permission)}<li>{permission}</li>{/each}
        </ul>
      {:else}
        <p class="st-hint">{t("It asks for no special access.")}</p>
      {/if}
    </div>
  {/each}

  <div class="bl-line">
    <span class="st-label" aria-hidden="true">{t("Install in")}</span>
    <div class="ws-segmented" role="radiogroup" aria-label={t("Install in")}>
      {#each targets as entry (entry.value)}
        <button class="ws-seg-btn" class:is-on={target === entry.value} type="button" role="radio" aria-checked={target === entry.value} tabindex={target === entry.value ? 0 : -1} onclick={() => (target = entry.value)} onkeydown={radioKeydown}>{entry.label}</button>
      {/each}
    </div>
  </div>

  {#if missing}
    <OtherBuild mode={missing} candidates={offer.candidates} adaptable={offer.adaptable} bind:other />
  {/if}

  {#if error}<p class="st-error" role="alert">{error}</p>{/if}

  <div class="bl-actions">
    <button class="st-btn st-btn--quiet" type="button" onclick={onCancel}>{t("Cancel")}</button>
    <button class="st-btn st-btn--primary" type="button" disabled={busy || !plan} onclick={() => void install()}>
      {busy ? t("Installing…") : t("Install")}
    </button>
  </div>
</div>
