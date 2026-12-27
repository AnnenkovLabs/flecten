<script lang="ts">
  import Connection from "./remote/Connection.svelte";
  import { browser } from "../lib/remote/state.svelte";
  import { t } from "../lib/i18n.svelte";
  import { onMount } from "svelte";
  import { controlWindow, type UpdaterStatus } from "../lib/desktop";
  import { modLabel } from "../lib/platform";
  import { updateSeat } from "../lib/themes/flexure/guest.svelte";
  import { updater } from "../lib/updater.svelte";
  import Icon from "./Icon.svelte";
  import MorphIcon from "./MorphIcon.svelte";
  import WorkspaceMode from "./WorkspaceMode.svelte";

  interface Props {
    sidebarHidden: boolean;
    inLines?: boolean;
    onToggleSidebar: () => void;
    onOpenSettings: () => void;
    mode: "agent" | "ide" | "atlas";
    onModeChange: (mode: "agent" | "ide" | "atlas") => void;
  }

  let { inLines, sidebarHidden, onToggleSidebar, onOpenSettings, mode, onModeChange }: Props = $props();

  const sidebarLabel = $derived(
    mode === "atlas" ? (sidebarHidden ? t("Show sidebar") : t("Hide sidebar")) : mode === "ide" ? (sidebarHidden ? t("Show files") : t("Hide files")) : (sidebarHidden ? t("Show projects panel") : t("Collapse projects panel")),
  );

  const updaterStatus = $derived(updater.status);
  const showUpdater = $derived(
    updaterStatus !== null && updaterStatus.enabled && updaterStatus.state !== "idle",
  );

  function updateLabel(status: UpdaterStatus): string {
    switch (status.state) {
      case "checking":
        return t("Checking for updates");
      case "available":
        return status.version ? t("Update {0}", [status.version]) : t("Update available");
      case "downloading":
        return t("Downloading {0}%", [status.percent ?? 0]);
      case "downloaded":
        return t("Restart");
      case "error":
        return t("Update error");
      default:
        return t("Update");
    }
  }

  function updateIcon(status: UpdaterStatus): "refresh" | "arrow-up" | "x" {
    if (status.state === "available") return "arrow-up";
    if (status.state === "error") return "x";
    return "refresh";
  }

  function updateTitle(status: UpdaterStatus): string {
    if (status.message) return status.message;
    if (status.state === "available") return t("Download update");
    if (status.state === "downloaded") return t("Install and restart");
    if (status.state === "error") return t("Check again");
    return updateLabel(status);
  }

  async function onUpdateClick(): Promise<void> {
    if (!updaterStatus) return;
    if (updaterStatus.state === "available") {
      await updater.download();
    } else if (updaterStatus.state === "downloaded") {
      await updater.install();
    } else if (updaterStatus.state === "error") {
      await updater.check();
    }
  }

  onMount(() => {
    updater.start();
  });
</script>

<header class="titlebar" data-harness-region="titlebar" data-mode={mode}>
  <div class="tb-left">
    <span class="brand">
      <Icon name="mark" size={17} />
      <span translate="no">Flecten</span>
    </span>
    <button
      class="tb-btn"
      type="button"
      aria-label={sidebarLabel}
      aria-expanded={!sidebarHidden}
      data-tooltip={`${sidebarLabel} (${modLabel}+B)`}
      onclick={onToggleSidebar}
    >
      <MorphIcon name={sidebarHidden ? "panel-left-open" : "panel-left-close"} />
    </button>
    {#if mode !== "agent" || sidebarHidden}
      <button class="tb-btn" type="button" aria-label={t("Settings")} data-tooltip={t("Settings")} onclick={onOpenSettings}>
        <Icon name="settings" />
      </button>
    {/if}
    {#if showUpdater && updaterStatus}
      <button
        class="tb-update"
        class:ready={updaterStatus.state === "downloaded"}
        class:error={updaterStatus.state === "error"}
        type="button"
        aria-label={updateTitle(updaterStatus)}
        data-tooltip={updateTitle(updaterStatus)}
        disabled={updaterStatus.state === "checking" || updaterStatus.state === "downloading"}
        {@attach updateSeat.take}
        onclick={onUpdateClick}
      >
        <MorphIcon name={updateIcon(updaterStatus)} size={14} />
        <span>{updateLabel(updaterStatus)}</span>
      </button>
    {/if}
  </div>
  <WorkspaceMode mode={inLines ? null : mode} onChange={onModeChange} />
  <div class="tb-right">
    {#if browser}<Connection />{:else}
    <button
      class="win-btn"
      type="button"
      aria-label={t("Minimize window")}
      onclick={() => controlWindow("minimize")}
    >
      <span class="win-min" aria-hidden="true"></span>
    </button>
    <button
      class="win-btn"
      type="button"
      aria-label={t("Maximize window")}
      onclick={() => controlWindow("maximize")}
    >
      <span class="win-max" aria-hidden="true"></span>
    </button>
    <button
      class="win-btn win-close"
      type="button"
      aria-label={t("Close window")}
      onclick={() => controlWindow("close")}
    >
      <Icon name="x" />
    </button>
    {/if}
  </div>
</header>

<style>
  .titlebar {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto minmax(0, 1fr);
    align-items: center;
    justify-content: space-between;
    background: var(--shell-frame, var(--sidebar));
    user-select: none;
    -webkit-app-region: drag;
  }

  .tb-left,
  .tb-right,
  .brand {
    display: flex;
    align-items: center;
  }

  .tb-left {
    gap: 6px;
    min-width: 0;
    padding-inline-start: 14px;
  }

  .brand {
    gap: 8px;
    margin-right: 8px;
    color: var(--primary);
    font-size: 14.5px;
    font-weight: 600;
    letter-spacing: -0.01em;
  }

  .brand span:nth-child(2) {
    color: var(--text);
  }

  .tb-btn,
  .win-btn {
    display: grid;
    place-items: center;
    color: var(--text-2);
    -webkit-app-region: no-drag;
    transition:
      background var(--t-touch) var(--ease),
      color var(--t-touch) var(--ease);
  }

  .tb-btn {
    flex: none;
    width: var(--control-h);
    height: var(--control-h);
    border-radius: calc(7px * var(--round));
  }

  .tb-btn:hover {
    background: color-mix(in srgb, var(--text) 6%, transparent);
    color: var(--text);
  }

  .tb-update {
    display: flex;
    align-items: center;
    gap: 6px;
    min-height: max(28px, var(--control-sm-h));
    min-width: 0;
    max-width: 230px;
    margin-left: 4px;
    padding: 0 10px;
    border-radius: calc(6px * var(--round));
    background: color-mix(in srgb, var(--text) 6%, transparent);
    color: var(--text-2);
    font-size: 12.5px;
    font-weight: 600;
    font-variant-numeric: tabular-nums;
    -webkit-app-region: no-drag;
    transition:
      background var(--t-touch) var(--ease),
      color var(--t-touch) var(--ease);
  }

  .tb-update span {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .tb-update:hover:not(:disabled) {
    background: color-mix(in srgb, var(--text) 10%, transparent);
    color: var(--text);
  }

  .tb-update:disabled {
    opacity: 0.75;
  }

  .tb-update.ready {
    color: var(--primary);
  }

  .tb-update.error {
    color: var(--error);
  }

  .tb-right {
    height: 100%;
    justify-self: end;
  }
  .win-btn {
    width: 46px;
    height: 100%;
    transition:
      background 140ms var(--ease),
      color 140ms var(--ease);
  }

  .win-btn:hover {
    background: color-mix(in srgb, var(--text) 8%, transparent);
    color: var(--text);
  }

  .win-close:hover {
    background: #c42b1c;
    color: #fff;
  }

  .win-btn:focus-visible {
    outline-offset: -3px;
  }

  @media (max-width: 760px) {
    .brand { display: none; }
    .tb-left { padding-inline-start: 4px; gap: 0; }
    .win-btn { width: 40px; }
    .tb-update { padding-inline: 7px; }
  }

  @media (max-width: 600px) {
    .tb-update span { display: none; }
    .win-btn { width: 32px; }
  }

  .win-min {
    width: 10px;
    height: 1px;
    background: currentColor;
  }

  .win-max {
    width: 9px;
    height: 9px;
    border: 1px solid currentColor;
    border-radius: 2px;
  }
</style>
