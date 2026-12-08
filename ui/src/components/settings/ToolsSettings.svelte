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
  import Icon from "../Icon.svelte";
  import SettingsNumber from "./SettingsNumber.svelte";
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
              <input bind:this={customInput} class="st-input st-mono" aria-label={t("Shell path")}
                placeholder={shellPlaceholder(profiles)}
                value={config.terminal.shell ?? ""}
                oninput={(event) => {
                  if (config.terminal) config.terminal.shell = event.currentTarget.value.trim() || undefined;
                }} />
            </SettingsRow>
          {/if}
          <SettingsNumber title={t("Command wait time, s")} description={t("After this, the command continues in the background.")}
            value={config.terminal.commandTimeoutMs} scale={1000} max={600_000}
            oninput={(value) => { if (config.terminal) config.terminal.commandTimeoutMs = value!; }} />
          <label class="st-switch st-row">
            <span class="st-switch-copy"><strong>{t("Notify when background commands finish")}</strong></span>
            <input type="checkbox" bind:checked={config.terminal.notifyOnExit} />
            <span class="st-switch-track" aria-hidden="true"></span>
          </label>
        </div>
      </div>
    {/if}
    <details class="st-details">
      <summary>{t("Advanced settings")}<Icon name="chevron-down" size={14} class="st-chevron" /></summary>
      <div class="st-details-body">
        {#if config.terminal}
          <div class="st-group">
            <h3 class="st-group-title">{t("Background processes")}</h3>
            <div class="st-card">
              <SettingsNumber title={t("Background command time limit, min")} description={t("Leave blank to let the command run until it finishes or is stopped.")}
                value={config.terminal.jobTimeoutMs} scale={60_000} optional
                oninput={(value) => { if (config.terminal) config.terminal.jobTimeoutMs = value; }} />
              <SettingsNumber title={t("Terminal lines")} value={config.terminal.scrollback} max={100_000}
                oninput={(value) => { if (config.terminal) config.terminal.scrollback = value!; }} />
              <SettingsNumber title={t("Concurrent processes")} value={config.terminal.maxProcesses} max={4096}
                oninput={(value) => { if (config.terminal) config.terminal.maxProcesses = value!; }} />
              <SettingsNumber title={t("Process memory, MiB")} value={config.terminal.maxMemoryMb} max={1_048_576}
                oninput={(value) => { if (config.terminal) config.terminal.maxMemoryMb = value!; }} />
            </div>
          </div>
        {/if}
        <div class="st-group">
          <h3 class="st-group-title">{t("Tool results")}</h3>
          <div class="st-card">
            <SettingsNumber title={t("Output, bytes")} value={config.tools.maxOutputBytes}
              oninput={(value) => (config.tools.maxOutputBytes = value!)} />
            <SettingsNumber title={t("Output, lines")} value={config.tools.maxOutputLines}
              oninput={(value) => (config.tools.maxOutputLines = value!)} />
            <SettingsNumber title={t("Lines read per call")} value={config.tools.readLimitLines}
              oninput={(value) => (config.tools.readLimitLines = value!)} />
            <SettingsNumber title={t("bash wait time, s")} value={config.tools.bashTimeoutMs} scale={1000}
              oninput={(value) => (config.tools.bashTimeoutMs = value!)} />
          </div>
          <p class="st-group-note">{t("The agent receives shortened output. The full result is saved in the tool log.")}</p>
        </div>
      </div>
    </details>
  </section>
{/if}
