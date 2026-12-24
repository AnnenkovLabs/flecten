<script lang="ts">
  import { tick } from "svelte";
  import { t } from "../../lib/i18n.svelte";
  import {
    CUSTOM_SHELL,
    isCustomShellValue,
    SYSTEM_DEFAULT_SHELL,
    shellPlaceholder,
    shellRowDescription,
    shellSelectOptions,
    shellSelectValue,
  } from "../../lib/settings/shell";
  import { settings } from "../../lib/settings.svelte";
  import Select from "../controls/Select.svelte";
  import SettingsRow from "./SettingsRow.svelte";

  const config = $derived(settings.settings);
  const profiles = $derived(settings.terminalProfiles);
  let customOpen = $state(false);
  let customInput = $state<HTMLInputElement | null>(null);
  let syncedConfig: typeof settings.settings = null;
  let syncedProfiles: typeof settings.terminalProfiles = [];

  $effect(() => {
    const current = settings.settings;
    const available = settings.terminalProfiles;
    if (current === syncedConfig && available === syncedProfiles) return;
    syncedConfig = current;
    syncedProfiles = available;
    customOpen = isCustomShellValue(current?.terminal?.shell, available);
  });

  const shellValue = $derived(shellSelectValue(config?.terminal?.shell, profiles, customOpen));
  const shellOptions = $derived(shellSelectOptions(profiles));
  const shellDescription = $derived(
    shellRowDescription(config?.terminal?.shell, profiles, customOpen),
  );
  const showCustomInput = $derived(shellValue === CUSTOM_SHELL);

  function selectShell(next: string): void {
    if (!config?.terminal) return;
    if (next === CUSTOM_SHELL) {
      customOpen = true;
      void tick().then(() => customInput?.focus({ preventScroll: true }));
      return;
    }
    customOpen = false;
    config.terminal.shell = next === SYSTEM_DEFAULT_SHELL ? undefined : next;
  }
</script>

{#if config}
  <section class="settings-section" aria-labelledby="settings-tools">
    <h2 id="settings-tools">{t("Terminal and tools")}</h2>
    {#if config.terminal}
      <div class="st-group">
        <h3 class="st-group-title">{t("Terminal")}</h3>
        <div class="st-card">
          <SettingsRow title={t("Shell")} description={shellDescription}>
            <Select class="st-input" aria-label={t("Shell")} value={shellValue}
              options={shellOptions} onchange={selectShell} />
          </SettingsRow>
          {#if showCustomInput}
            <SettingsRow title={t("Shell path")} stacked>
              <input bind:this={customInput} class="st-input" aria-label={t("Shell path")}
                placeholder={shellPlaceholder(profiles)}
                value={config.terminal.shell ?? ""}
                oninput={(event) => {
                  if (config.terminal) config.terminal.shell = event.currentTarget.value.trim() || undefined;
                }} />
            </SettingsRow>
          {/if}
          <label class="st-switch st-row">
            <span class="st-switch-copy"><strong>{t("Notify when background commands finish")}</strong></span>
            <input type="checkbox" bind:checked={config.terminal.notifyOnExit} />
            <span class="st-switch-track" aria-hidden="true"></span>
          </label>
        </div>
      </div>
    {/if}
  </section>
{/if}
