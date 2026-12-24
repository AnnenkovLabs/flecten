<script lang="ts">
  import { browser } from "../../lib/remote/state.svelte";
  import Select from "../controls/Select.svelte";
  import { t } from "../../lib/i18n.svelte";
  import { serviceRecovery as recovery } from "../../lib/run/service-recovery.svelte";
  import { canRestartHost, requestAgent, restartHost, sendAgent } from "../../lib/desktop";
  import packageJson from "../../../../package.json?raw";
  import { settings } from "../../lib/settings.svelte";
  import { configScope } from "../../lib/settings-utils";
  import { updater } from "../../lib/updater.svelte";
  import CopyButton from "../CopyButton.svelte";
  import Icon from "../Icon.svelte";

  function currentVersion(): string {
    try {
      const parsed = JSON.parse(packageJson) as { version?: unknown };
      return typeof parsed.version === "string" ? parsed.version : t("unknown");
    } catch {
      return t("unknown");
    }
  }

  const VERSION = currentVersion();
  const config = $derived(settings.settings);
  const scope = $derived({
    ...configScope(settings.info?.cwd),
    path: settings.info?.configPath ?? configScope(settings.info?.cwd).path,
  });
  const telemetryEnabled = $derived(config?.telemetry?.enabled ?? true);
  const telemetryInfo = $derived(settings.info?.telemetry);
  let bundlePath = $state("");

  function restartService(): void {
    if (!recovery.disconnected) {
      void recovery.request(restartHost);
      return;
    }
    recovery.lost();
    if (!sendAgent({ type: "hello" })) recovery.failed();
  }

  async function reportText(): Promise<string> {
    const response = await requestAgent({ type: "diagnostics.export" });
    if (!response.ok || !response.diagnostics) {
      throw new Error(response.error ?? t("Could not collect diagnostics. Try again."));
    }
    bundlePath = response.diagnostics.path;
    return JSON.stringify(response.diagnostics.report, null, 2);
  }

  function setTelemetry(enabled: boolean): void {
    if (!config) return;
    let diagnostics = config.telemetry?.diagnostics ?? true;
    let usage = config.telemetry?.usage ?? true;
    if (enabled && !diagnostics && !usage) diagnostics = usage = true;
    config.telemetry = { ...config.telemetry, diagnostics, usage, enabled };
  }

  function setChannel(channel: "stable" | "beta"): void {
    if (!config) return;
    config.update = { autoCheck: true, autoDownload: true, installOnQuit: true, ...config.update, channel };
  }

  const updateBusy = $derived(
    updater.status?.state === "checking" || updater.status?.state === "downloading",
  );
  const updateConfigured = $derived(updater.status !== null && updater.status.enabled);

  function updateStateLabel(): string {
    const status = updater.status;
    if (!status || !status.enabled) return t("This build does not include an update feed.");
    switch (status.state) {
      case "checking":
        return t("Checking for updates");
      case "available":
        return status.version ? t("Update {0}", [status.version]) : t("Update available");
      case "downloading":
        return t("Downloading {0}%", [status.percent ?? 0]);
      case "downloaded":
        return status.version
          ? t("Version {0} is ready to install.", [status.version])
          : t("Install and restart");
      case "error":
        return status.message ?? t("Update error");
      default:
        return t("Up to date");
    }
  }

  function updateActionLabel(): string {
    const state = updater.status?.state;
    if (state === "available") return t("Download update");
    if (state === "downloaded") return t("Install and restart");
    return t("Check now");
  }

  async function onUpdateAction(): Promise<void> {
    const state = updater.status?.state;
    if (state === "available") await updater.download();
    else if (state === "downloaded") await updater.install();
    else await updater.check();
  }
</script>

<section class="settings-section" aria-labelledby="settings-about">
  <h2 id="settings-about">{t("About")}</h2>

  <div class="st-card">
    <div class="st-about-row">
      <span>{t("Version")}</span>
      <span>{VERSION}</span>
    </div>
    {#if canRestartHost()}
      <div class="st-about-row">
        <span>{t("Background service")}</span>
        <button
          class="st-btn st-btn--quiet st-btn--sm"
          type="button"
          disabled={recovery.active}
          aria-busy={recovery.active}
          onclick={restartService}
        >
          {recovery.disconnected ? t("Retry") : t("Restart service")}
        </button>
      </div>
      {#if recovery.problem && !recovery.disconnected}<p class="st-hint" role="status">{recovery.problem}</p>{/if}
    {/if}
  </div>

  {#if config}
    {#if !browser}<div class="st-card update-card">
      <div class="st-row">
        <div class="st-row-copy">
          <span class="st-row-title">{t("Updates")}</span>
          <span class="st-row-desc" class:error={updater.status?.state === "error"}>{updateStateLabel()}</span>
        </div>
        <button class="st-btn st-btn--quiet st-btn--sm" type="button" disabled={updateBusy || !updateConfigured} onclick={onUpdateAction}>{updateActionLabel()}</button>
      </div>
      <label class="st-row">
        <span class="st-row-copy st-row-title">{t("Update channel")}</span>
        <Select class="st-input channel-select" value={config.update?.channel ?? "beta"} onchange={(value) => setChannel(value === "beta" ? "beta" : "stable")}
          options={[{ value: "stable", label: t("Stable") }, { value: "beta", label: t("Beta") }]} />
      </label>
    </div>{/if}
    <div class="st-card telemetry-card">
      <label class="st-switch st-row">
        <span class="st-switch-copy">
          <strong>{t("Send anonymous telemetry")}</strong>
          <span>{t("Anonymous usage, error, and performance metrics via PostHog. No prompts, code, file paths, or keys.")}</span>
        </span>
        <input type="checkbox" checked={telemetryEnabled} onchange={(event) => setTelemetry(event.currentTarget.checked)} />
        <span class="st-switch-track" aria-hidden="true"></span>
      </label>
      {#if telemetryInfo?.disabledByEnv}
        <p class="st-hint">{t("Paused by DO_NOT_TRACK or FLECTEN_TELEMETRY=0.")}</p>
      {/if}
    </div>
  {/if}
  <details class="st-details">
    <summary>{t("Diagnostics")}<Icon name="chevron-down" size={14} class="st-chevron" /></summary>
    <div class="st-details-body">
      <div class="st-card">
        <div class="st-about-row">
          <span>{t("Configuration")}</span>
          <span class="wrap">{scope.path || t("unknown")}</span>
        </div>
      </div>

      <div class="about-actions">
        <CopyButton text={reportText} label={t("Copy report")} caption={t("Copy report")} />
        {#if bundlePath}<span class="st-hint wrap">{t("Saved: {0}", [bundlePath])}</span>{/if}
      </div>
    </div>
  </details>
</section>

<style>
  .st-row-desc.error { color: var(--error); }
  .update-card :global(.channel-select) { width: 160px; flex: none; }
  .st-card > .st-hint { margin: 0; padding: 10px 12px; }
  .settings-section > .st-details { background: var(--surface); box-shadow: inset 0 0 0 1px var(--line); }
  .settings-section > .st-details > summary { min-height: 44px; padding-block: 8px; font-size: 13px; }
  .about-actions { flex-wrap: wrap; }
</style>
