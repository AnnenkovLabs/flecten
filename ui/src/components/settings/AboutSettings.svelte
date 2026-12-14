<script lang="ts">
  import Select from "../controls/Select.svelte";
  import { t } from "../../lib/i18n.svelte";
  import { serviceRecovery as recovery } from "../../lib/run/service-recovery.svelte";
  import { canRestartHost, requestAgent, restartHost, sendAgent } from "../../lib/desktop";
  import packageJson from "../../../../package.json?raw";
  import { settings } from "../../lib/settings.svelte";
  import { configScope, diagnosticsPath } from "../../lib/settings-utils";
  import { updater } from "../../lib/updater.svelte";
  import CatalogBar from "../CatalogBar.svelte";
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

  function secretBackendLabel(value: string | undefined): string {
    if (value === "keychain") return "Keychain";
    if (value === "file") return t("File");
    return value || t("unknown");
  }

  const VERSION = currentVersion();
  const config = $derived(settings.settings);
  const scope = $derived({
    ...configScope(settings.info?.cwd),
    path: settings.info?.configPath ?? configScope(settings.info?.cwd).path,
  });
  const diagnostics = $derived(diagnosticsPath(settings.info?.cwd));
  const telemetryEnabled = $derived(config?.telemetry?.enabled ?? true);
  const telemetryDiagnostics = $derived(telemetryEnabled && (config?.telemetry?.diagnostics ?? true));
  const telemetryUsage = $derived(telemetryEnabled && (config?.telemetry?.usage ?? true));
  const telemetryInfo = $derived(settings.info?.telemetry);
  let bundlePath = $state("");
  let copyError = $state("");
  let sendingTelemetry = $state(false);
  let telemetryNotice = $state("");
  let telemetryError = $state("");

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

  function telemetryStatusLabel(): string {
    if (!telemetryEnabled) return t("Disabled in settings");
    if (telemetryInfo?.disabledByEnv) return t("Paused by environment");
    if (telemetryInfo && !telemetryInfo.configured) return t("Not configured in this build");
    return t("Active");
  }

  function patchTelemetry(patch: {
    enabled?: boolean;
    diagnostics?: boolean;
    usage?: boolean;
    endpoint?: string | undefined;
  }): void {
    if (!config) return;
    let enabled = patch.enabled ?? config.telemetry?.enabled ?? true;
    let diagnostics =
      patch.diagnostics ?? (patch.enabled !== undefined ? patch.enabled : (config.telemetry?.diagnostics ?? true));
    let usage =
      patch.usage ?? (patch.enabled !== undefined ? patch.enabled : (config.telemetry?.usage ?? true));
    if (patch.diagnostics !== undefined || patch.usage !== undefined) {
      enabled = diagnostics || usage;
    } else if (!enabled) {
      diagnostics = false;
      usage = false;
    } else if (!diagnostics && !usage) {
      diagnostics = true;
      usage = true;
    }
    const endpoint = "endpoint" in patch ? patch.endpoint : config.telemetry?.endpoint;
    config.telemetry = {
      enabled,
      diagnostics,
      usage,
      ...(endpoint ? { endpoint } : {}),
    };
  }

  async function sendTestTelemetry(): Promise<void> {
    sendingTelemetry = true;
    telemetryNotice = "";
    telemetryError = "";
    try {
      const response = await requestAgent({ type: "telemetry.send" });
      if (!response.ok) throw new Error(response.error ?? t("Could not send"));
      telemetryNotice = t("Test event sent");
    } catch (error) {
      telemetryError = error instanceof Error ? error.message : t("Could not send");
    } finally {
      sendingTelemetry = false;
    }
  }

  type UpdatePatch = {
    channel?: "stable" | "beta";
    feedUrl?: string | undefined;
    github?: { owner: string; repo: string } | undefined;
    autoCheck?: boolean;
    autoDownload?: boolean;
    installOnQuit?: boolean;
  };

  function patchUpdate(patch: UpdatePatch): void {
    if (!config) return;
    const feedUrl = patch.feedUrl !== undefined ? patch.feedUrl : config.update?.feedUrl;
    const github = patch.github !== undefined ? patch.github : config.update?.github;
    config.update = {
      channel: patch.channel ?? config.update?.channel ?? "beta",
      autoCheck: patch.autoCheck ?? config.update?.autoCheck ?? true,
      autoDownload: patch.autoDownload ?? config.update?.autoDownload ?? true,
      installOnQuit: patch.installOnQuit ?? config.update?.installOnQuit ?? true,
      ...(feedUrl ? { feedUrl } : {}),
      ...(github ? { github } : {}),
    };
  }

  function patchGithub(field: "owner" | "repo", value: string): void {
    const current = config?.update?.github ?? { owner: "", repo: "" };
    const next = { ...current, [field]: value.trim() };
    patchUpdate({ github: next.owner && next.repo ? next : undefined });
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
    <div class="st-about-row">
      <span>{t("Onboarding")}</span>
      <button
        class="st-btn st-btn--quiet st-btn--sm"
        type="button"
        onclick={() => settings.reopenOnboarding()}
      >
        {t("Show onboarding again")}
      </button>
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

  <details class="st-details" ontoggle={(event) => { if (event.currentTarget.open) void settings.loadCatalogStatus(); }}>
    <summary>{t("Diagnostics")}<Icon name="chevron-down" size={14} class="st-chevron" /></summary>
    <div class="st-details-body">
      <div class="st-card">
        <div class="st-about-row">
          <span>{t("Working directory")}</span>
          <span class="st-mono wrap">{settings.info?.cwd || t("unknown")}</span>
        </div>
        <div class="st-about-row">
          <span>{t("Configuration")}</span>
          <span class="st-mono wrap">{scope.path || t("unknown")}</span>
        </div>
        <div class="st-about-row">
          <span>{t("Diagnostics")}</span>
          <span class="st-mono wrap">{diagnostics || t("unknown")}</span>
        </div>
        <div class="st-about-row">
          <span>{t("Secrets")}</span>
          <span>{secretBackendLabel(settings.info?.secretBackend)}</span>
        </div>
        <div class="st-about-row">
          <span>{t("Directory")}</span>
          <CatalogBar />
        </div>
      </div>

      <div class="about-actions">
        <CopyButton text={reportText} label={t("Copy report")} caption={t("Copy report")} pendingLabel={t("Collecting report")} />
        {#if bundlePath}<span class="st-hint wrap">{t("Saved: {0}", [bundlePath])}</span>{/if}
        {#if copyError}<span class="st-error" role="alert">{copyError}</span>{/if}
      </div>
    </div>
  </details>
  {#if config}
    <div class="st-card update-card">
      <div class="st-about-row">
        <span>{t("Updates")}</span>
        <span class="update-state" class:error={updater.status?.state === "error"}>{updateStateLabel()}</span>
      </div>
      <div class="update-actions">
        <button class="st-btn st-btn--quiet" type="button" disabled={updateBusy || !updateConfigured} onclick={onUpdateAction}>{updateActionLabel()}</button>
      </div>
      <label class="st-field">
        <span class="st-label">{t("Update channel")}</span>
        <Select class="st-input" value={config.update?.channel ?? "beta"} onchange={(value) => patchUpdate({ channel: value === "beta" ? "beta" : "stable" })}
          options={[{ value: "stable", label: t("Stable") }, { value: "beta", label: t("Beta") }]} />
      </label>
      <label class="st-switch">
        <span class="st-switch-copy"><strong>{t("Check for updates automatically")}</strong></span>
        <input type="checkbox" checked={config.update?.autoCheck ?? true} onchange={(event) => patchUpdate({ autoCheck: event.currentTarget.checked })} />
        <span class="st-switch-track" aria-hidden="true"></span>
      </label>
      <label class="st-switch">
        <span class="st-switch-copy"><strong>{t("Download updates automatically")}</strong></span>
        <input type="checkbox" checked={config.update?.autoDownload ?? true} onchange={(event) => patchUpdate({ autoDownload: event.currentTarget.checked })} />
        <span class="st-switch-track" aria-hidden="true"></span>
      </label>
      <label class="st-switch">
        <span class="st-switch-copy"><strong>{t("Install updates when quitting")}</strong></span>
        <input type="checkbox" checked={config.update?.installOnQuit ?? true} onchange={(event) => patchUpdate({ installOnQuit: event.currentTarget.checked })} />
        <span class="st-switch-track" aria-hidden="true"></span>
      </label>
      <details class="st-details">
        <summary>{t("Update source")}<Icon name="chevron-down" size={14} class="st-chevron" /></summary>
        <div class="st-details-body">
          <label class="st-field">
            <span class="st-label">{t("GitHub owner")}</span>
            <input class="st-input" translate="no" value={config.update?.github?.owner ?? ""} placeholder="AnnenkovLabs" onchange={(event) => patchGithub("owner", event.currentTarget.value)} />
          </label>
          <label class="st-field">
            <span class="st-label">{t("GitHub repository")}</span>
            <input class="st-input" translate="no" value={config.update?.github?.repo ?? ""} placeholder="flecten" onchange={(event) => patchGithub("repo", event.currentTarget.value)} />
          </label>
          <label class="st-field">
            <span class="st-label">{t("Update feed URL")}</span>
            <input class="st-input" type="url" value={config.update?.feedUrl ?? ""} placeholder="https://" onchange={(event) => patchUpdate({ feedUrl: event.currentTarget.value.trim() || undefined })} />
          </label>
          <p class="st-hint">{t("In packaged builds, empty GitHub fields use the product releases. A feed URL takes priority.")}</p>
        </div>
      </details>
    </div>
    <div class="st-card telemetry-card">
      <label class="st-switch">
        <span class="st-switch-copy">
          <strong>{t("Send anonymous telemetry")}</strong>
          <span>{t("Anonymous usage, error, and performance metrics via PostHog. No prompts, code, file paths, or keys.")}</span>
        </span>
        <input type="checkbox" checked={telemetryEnabled} onchange={(event) => patchTelemetry({ enabled: event.currentTarget.checked })} />
        <span class="st-switch-track" aria-hidden="true"></span>
      </label>
      <div class="telemetry-categories">
        <label class="st-switch telemetry-sub">
          <span class="st-switch-copy">
            <strong>{t("Stability and error diagnostics")}</strong>
            <span>{t("Crash codes, provider retries, failed tool calls, and startup speed. Helps catch broken updates and API changes early. Never includes your data.")}</span>
          </span>
          <input type="checkbox" checked={telemetryDiagnostics} onchange={(event) => patchTelemetry({ diagnostics: event.currentTarget.checked })} />
          <span class="st-switch-track" aria-hidden="true"></span>
        </label>
        <label class="st-switch telemetry-sub">
          <span class="st-switch-copy">
            <strong>{t("Feature usage metrics")}</strong>
            <span>{t("Which built-in views, modes, and tools are used most, plus aggregate token and cache ratios. Helps focus development on what you actually use.")}</span>
          </span>
          <input type="checkbox" checked={telemetryUsage} onchange={(event) => patchTelemetry({ usage: event.currentTarget.checked })} />
          <span class="st-switch-track" aria-hidden="true"></span>
        </label>
      </div>
      {#if telemetryInfo?.disabledByEnv}
        <p class="st-hint">{t("Paused by DO_NOT_TRACK or FLECTEN_TELEMETRY=0.")}</p>
      {/if}
      <details class="st-details">
        <summary>{t("Telemetry details")}<Icon name="chevron-down" size={14} class="st-chevron" /></summary>
        <div class="st-details-body">
          <div class="st-card">
            <div class="st-about-row">
              <span>{t("Status")}</span>
              <span>{telemetryStatusLabel()}</span>
            </div>
            <div class="st-about-row">
              <span>{t("Anonymous ID")}</span>
              <span class="st-mono wrap">{telemetryInfo?.distinctId || t("unknown")}</span>
            </div>
          </div>
          <label class="st-field">
            <span class="st-label">{t("PostHog host")}</span>
            <input
              class="st-input"
              type="url"
              value={config.telemetry?.endpoint ?? ""}
              placeholder={telemetryInfo?.host || "https://eu.i.posthog.com"}
              oninput={(event) => patchTelemetry({ endpoint: event.currentTarget.value.trim() || undefined })}
            />
          </label>
          <p class="st-hint">{t("Set DO_NOT_TRACK=1 or FLECTEN_TELEMETRY=0 to disable telemetry in any workspace.")}</p>
          <div class="telemetry-actions">
            <button
              class="st-btn st-btn--quiet"
              type="button"
              disabled={settings.dirty || !telemetryEnabled || sendingTelemetry}
              onclick={sendTestTelemetry}
            >
              {t("Send test event")}
            </button>
            {#if telemetryNotice}<span class="st-hint">{telemetryNotice}</span>{/if}
            {#if telemetryError}<span class="st-error" role="alert">{telemetryError}</span>{/if}
          </div>
        </div>
      </details>
    </div>
  {/if}
</section>

<style>
  .update-card { display: grid; gap: 12px; padding: 16px; }
  .update-state { text-align: right; overflow-wrap: break-word; }
  .update-state.error { color: var(--error); }
  .update-actions { display: flex; }
  .telemetry-card { display: grid; gap: 12px; padding: 16px; }
  .telemetry-card > * + * { border-top: 0; }
  .telemetry-categories { display: grid; gap: 8px; padding: 10px 0 2px 14px; border-left: 1px solid var(--line); }
  .telemetry-sub { min-height: 38px; }
  .telemetry-actions { display: flex; align-items: center; gap: 12px; flex-wrap: wrap; }
  .about-actions { flex-wrap: wrap; }
</style>
