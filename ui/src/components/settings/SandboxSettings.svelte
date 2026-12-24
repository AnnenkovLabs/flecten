<script lang="ts">
  import { t } from "../../lib/i18n.svelte";
  import { settings } from "../../lib/settings.svelte";

  const config = $derived(settings.settings);
</script>

{#if config?.sandbox}
  <section class="st-group" aria-labelledby="settings-sandbox">
    <h3 id="settings-sandbox" class="st-group-title">{t("Process isolation")}</h3>

    <div class="st-card">
      <label class="st-switch st-row">
        <span class="st-switch-copy">
          <strong>{t("Isolate processes")}</strong>
          <span>{t("Limit commands to the project and approved folders.")}</span>
        </span>
        <input type="checkbox" bind:checked={config.sandbox.enabled} />
        <span class="st-switch-track" aria-hidden="true"></span>
      </label>

      {#if config.sandbox.enabled}
        <label class="st-switch st-row">
          <span class="st-switch-copy">
            <strong>{t("Allow network in isolated commands")}</strong>
            <span>{t("Allow shell commands inside the sandbox to reach websites and external services.")}</span>
          </span>
          <input type="checkbox" bind:checked={config.sandbox.allowNetwork} />
          <span class="st-switch-track" aria-hidden="true"></span>
        </label>
      {/if}
    </div>

    {#if config.sandbox.enabled && settings.info?.sandbox?.enabled}
      {#if settings.info.sandbox.available}
        <p class="st-group-note" role="status">
          {t("OS sandbox available")}: {settings.info.sandbox.kind}.
        </p>
      {:else}
        <p class="st-status st-status--warn" role="status">
          {t("OS sandbox unavailable")}: {settings.info.sandbox.reason}
        </p>
      {/if}
    {/if}
  </section>
{/if}
