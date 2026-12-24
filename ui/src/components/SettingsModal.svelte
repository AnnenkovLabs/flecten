<script lang="ts">
  import { browser } from "../lib/remote/state.svelte";
  import { getDesktop } from "../lib/desktop";
  import { phone } from "../lib/phone.svelte";
  import RemoteSettings from "./remote/RemoteSettings.svelte";
  import BrowserSettings from "./remote/BrowserSettings.svelte";
  import PhoneAppearance from "./remote/PhoneAppearance.svelte";
  import ServerSection from "./server/ServerSection.svelte";
  import ComputersSection from "./computers/ComputersSection.svelte";
  import { openFolders } from "../lib/computers/folder-browser.svelte";
  import ComputerSettingsNote from "./computers/ComputerSettingsNote.svelte";
  import { tick, untrack } from "svelte";
  import { moveInList } from "../lib/settings/navigation";
  import SettingsSearch from "./settings/SettingsSearch.svelte";
  import type { HookRun } from "../../../shared/hooks";
  import type { DictionaryStore } from "../lib/dictionary.svelte";
  let { hookRuns = [], dictionary, location }: { hookRuns?: HookRun[]; dictionary: DictionaryStore; location?: string | undefined } = $props();
  import { t } from "../lib/i18n.svelte";
  import { modal } from "../lib/modal";
  import { overlayPresence } from "../lib/overlay-presence";
  import "./settings-surface.css";
  import "./settings-layout.css";
  import "./settings-sections.css";
  import "./settings-polish.css";
  import { isModifier, shortcutLabel } from "../lib/platform";
  import { settingsSection } from "../lib/motion";
  import { settings } from "../lib/settings.svelte";
  import { trackScreen } from "../lib/telemetry";
  import { closeAction } from "../lib/settings-utils";
  import {
    SETTINGS_SECTIONS,
    searchSettingsSections,
    type SettingsSectionId,
  } from "../lib/settings/sections";
  import AddProviderModal from "./AddProviderModal.svelte";
  import ProviderProtectionConsent from "./ProviderProtectionConsent.svelte";
  import Icon from "./Icon.svelte";
  import ProviderEditor from "./ProviderEditor.svelte";
  import ModulesSettings from "./settings/ModulesSettings.svelte";
  import ServiceRecovery from "./ServiceRecovery.svelte";
  import AboutSettings from "./settings/AboutSettings.svelte";
  import AppearanceSettings from "./settings/AppearanceSettings.svelte";
  import ThemesSettings from "./settings/ThemesSettings.svelte";
  import GeneralSettings from "./settings/GeneralSettings.svelte";
  import ModelsSettings from "./settings/ModelsSettings.svelte";
  import ScheduleSettings from "./settings/ScheduleSettings.svelte";
  import { chatLinks } from "../lib/chats";
  import PermissionsSettings from "./settings/PermissionsSettings.svelte";
  import ServerSettings from "./settings/ServerSettings.svelte";
  import McpSettings from "./settings/mcp/McpSettings.svelte";
  import SkillsSettings from "./settings/SkillsSettings.svelte";
  import ToolsSettings from "./settings/ToolsSettings.svelte";
  import DictionarySettings from "./settings/DictionarySettings.svelte";
  import ProvidersRail from "./settings/ProvidersRail.svelte";
  import WebSearchEditor from "./settings/WebSearchEditor.svelte";
  import BrowserSection from "./browser-library/BrowserSection.svelte";

  let dialogEl = $state<HTMLDialogElement | null>(null);
  let scrollEl = $state<HTMLDivElement | null>(null);
  let sectionNav = $state<HTMLElement>();
  let discardOpener: HTMLElement | null = null;
  let showLoading = $state(false);
  let section = $state<SettingsSectionId>("general");
  let previousSection = $state<SettingsSectionId>("general");
  let confirmDiscard = $state(false);
  let wasOpen = false;
  let backdropDown = false;
  let pendingScrollRestore: number | null = null;
  const sectionScroll = new Map<SettingsSectionId, number>();

  const chats = chatLinks();
  const config = $derived(settings.settings);
  const matches = $derived(searchSettingsSections(phone.current ? "" : settings.search).filter(entry =>
    entry.id === "remote" ? browser || !!getDesktop()?.remote : !phone.current || entry.id === "appearance" || entry.id === "about" || entry.id === "server" || entry.id === "computers"));
  /** These have nothing to save through the dialog's own button. */
  const selfSaving = $derived(section === "remote" || section === "server" || section === "computers" || section === "schedule" || section === "mcp" || section === "browser");
  const contextError = $derived(settings.validationIssue);
  const backLabel = $derived(
    SETTINGS_SECTIONS.find((entry) => entry.id === previousSection)?.label ?? t("Previous"),
  );
  const saveTitle = $derived(
    contextError
      ? contextError
      : settings.dirty
        ? t("Save ({0})", [shortcutLabel("s")])
        : t("No changes"),
  );

  function selectSection(next: SettingsSectionId): void {
    if (next === section) return;
    if (next === "providers" && section !== "providers") {
      previousSection = section;
      sectionScroll.set(section, scrollEl?.scrollTop ?? 0);
    }
    pendingScrollRestore = null;
    section = next;
    if (next === "providers") {
      void tick().then(() => dialogEl?.querySelector<HTMLElement>(".provider-mode-tab.current")?.focus());
    }
  }

  function openMatch(): void {
    const first = matches[0];
    if (!first) return;
    selectSection(first.id);
    settings.search = "";
    if (first.id !== "providers") void tick().then(focusSection);
  }

  function focusSection(): void {
    sectionNav?.querySelector<HTMLElement>('[aria-current="true"]')?.focus();
  }

  function navigateSections(event: KeyboardEvent): void {
    if (event.key === "ArrowRight" && !event.altKey && !event.metaKey && !event.ctrlKey) {
      const control = scrollEl?.querySelector<HTMLElement>(
        'button:enabled, input:enabled, textarea:enabled, summary, a[href]',
      );
      if (control) {
        event.preventDefault();
        control.focus();
      }
      return;
    }
    moveInList(event, sectionNav ?? null, ".section-main");
  }

  function leaveProviders(): void {
    const target: SettingsSectionId =
      previousSection === "providers" ? "general" : previousSection;
    pendingScrollRestore = sectionScroll.get(target) ?? 0;
    section = target;
    void tick().then(focusSection);
  }

  $effect(() => {
    if (settings.open && !wasOpen) {
      const initial = settings.requestedSection ?? (phone.current ? "remote" : "general");
      section = initial;
      previousSection = initial === "providers" ? "general" : initial;
      sectionScroll.clear();
      pendingScrollRestore = null;
      settings.requestedSection = null;
      confirmDiscard = false;
    }
    if (settings.open && phone.current && !matches.some(entry => entry.id === section)) section = matches[0]?.id ?? "about";
    wasOpen = settings.open;
  });

  // A button inside one section leads to another while the dialog is open.
  $effect(() => {
    const requested = settings.requestedSection;
    if (!settings.open || !wasOpen || !requested) return;
    settings.requestedSection = null;
    untrack(() => selectSection(requested));
  });

  $effect(() => {
    // An agent may ask for another page while the dialog is already open.
    const next = settings.requestedSection;
    if (!settings.open || !next) return;
    settings.requestedSection = null;
    untrack(() => selectSection(next));
  });
  $effect(() => { settings.activeSection = section; });

  $effect(() => {
    if (!settings.dirty && confirmDiscard) confirmDiscard = false;
  });

  $effect(() => {
    void section;
    void settings.selected;
    void settings.providerTab;
    void settings.selectedSearchProvider;
    if (scrollEl) {
      const targetScroll = pendingScrollRestore;
      pendingScrollRestore = null;
      if (targetScroll !== null) {
        const container = scrollEl;
        queueMicrotask(() => {
          container.scrollTop = targetScroll;
        });
      } else {
        scrollEl.scrollTop = 0;
      }
    }
    if (settings.open && section !== "server" && section !== "computers") trackScreen("settings", `settings:${section}`, "focus", window.innerWidth);
  });

  $effect(() => {
    if (!settings.open || !settings.loading || settings.settings) {
      showLoading = false;
      return;
    }
    const timer = setTimeout(() => (showLoading = true), 200);
    return () => clearTimeout(timer);
  });

  function requestClose(): void {
    if (closeAction(settings.dirty) === "confirm") {
      if (!confirmDiscard) {
        discardOpener = document.activeElement instanceof HTMLElement ? document.activeElement : null;
        confirmDiscard = true;
      }
      void tick().then(() => dialogEl?.querySelector<HTMLElement>(".discard-actions button")?.focus());
      return;
    }
    settings.close();
  }

  function stay(): void {
    confirmDiscard = false;
    void tick().then(() => {
      const target = discardOpener?.isConnected
        ? discardOpener
        : dialogEl?.querySelector<HTMLElement>(".foot-actions button");
      target?.focus({ preventScroll: true });
      discardOpener = null;
    });
  }

  function discardAndClose(): void {
    settings.discard();
    settings.close();
    confirmDiscard = false;
  }

  function isOutsideDialog(event: MouseEvent): boolean {
    if (!dialogEl || event.target !== dialogEl) return false;
    const rect = dialogEl.getBoundingClientRect();
    return (
      event.clientX < rect.left ||
      event.clientX > rect.right ||
      event.clientY < rect.top ||
      event.clientY > rect.bottom
    );
  }

  function onKeydown(event: KeyboardEvent): void {
    if (!settings.open || settings.addOpen) return;
    if (!isModifier(event) || event.key.toLowerCase() !== "s") return;
    event.preventDefault();
    if (settings.canSave) void settings.save();
  }
</script>

<svelte:window onkeydown={onKeydown} />

{#if settings.open}
  <dialog
    aria-busy={settings.loading}
    class="settings-dialog st-dialog"
    bind:this={dialogEl}
    use:modal={() => dialogEl}
    transition:overlayPresence|global
    tabindex="-1"
    aria-labelledby="settings-title"
    onpointerdown={(event) => {
      backdropDown = event.button === 0 && isOutsideDialog(event);
    }}
    onclick={(event) => {
      if (backdropDown && isOutsideDialog(event)) requestClose();
      backdropDown = false;
    }}
    oncancel={(event) => {
      event.preventDefault();
      if (confirmDiscard) {
        stay();
        return;
      }
      requestClose();
    }}
  >
    {#if settings.open}<ServiceRecovery />{/if}
    <header class="settings-head">
      <h1 id="settings-title">{t("Settings")}</h1>
      <button
        class="st-icon-btn"
        type="button"
        aria-label={t("Close settings")}
        data-tooltip={t("Close settings (Esc)")}
        onclick={requestClose}
      >
        <Icon name="x" size={17} />
      </button>
    </header>

    <div class="settings-body">
      <aside class="rail" aria-label={t("Settings sections")}>
        {#if section === "providers"}
          <ProvidersRail {backLabel} onBack={leaveProviders} />
        {:else}
          {#if !phone.current}<SettingsSearch
            class="settings-search"
            bind:value={settings.search}
            label={t("Search sections and fields")}
            placeholder={t("Search settings")}
            results={() => sectionNav}
            onEnter={openMatch}
          />{/if}

          <nav class="section-nav" bind:this={sectionNav} aria-label={t("Settings sections")}>
            {#each matches as entry (entry.id)}
              <div class="section-row" class:is-active={section === entry.id}>
                <button
                  class="section-main"
                  onkeydown={navigateSections}
                  type="button"
                  aria-current={section === entry.id ? "true" : undefined}
                  onclick={() => {
                    selectSection(entry.id);
                    settings.search = "";
                  }}
                >
                  <Icon name={entry.icon} size={16} />
                  <span class="section-name">{entry.label}</span>
                </button>
              </div>
            {/each}
            {#if matches.length === 0}
              <div class="st-empty rail-empty" role="status">{t("No results found.")}</div>
            {/if}
          </nav>
        {/if}
      </aside>

      <div class="settings-main">
        <div
          class="main-scroll"
          inert={settings.loading && !selfSaving && !phone.current}
          bind:this={scrollEl}
          use:settingsSection={section === "providers" ? `${section}:${settings.providerTab}:${settings.providerTab === "models" ? (settings.selected ?? "") : settings.selectedSearchProvider}` : section}
        >
          <ComputerSettingsNote {section} {location} />
          {#if section === "remote"}
            {#if browser}<BrowserSettings />{:else}<RemoteSettings />{/if}
          {:else if section === "server"}
            <ServerSection />
          {:else if section === "computers"}
            <ComputersSection onOpenFolders={(computer) => { requestClose(); if (!settings.open) openFolders(computer); }} />
          {:else if section === "schedule"}
            <ScheduleSettings onOpenChat={(id) => { requestClose(); if (!settings.open) chats?.open(id); }} />
          {:else if phone.current && section === "appearance"}
            <PhoneAppearance />
          {:else if phone.current && section === "about"}
            <AboutSettings />
          {:else if !config && settings.error}
            <div class="st-empty load-error" role="alert">
              <span>{t("Could not load settings.")}</span>
              <span class="st-hint">{settings.error}</span>
              <button
                class="st-btn st-btn--quiet st-btn--sm"
                type="button"
                onclick={() => settings.load()}
              > {t("Retry")} </button>
            </div>
          {:else if !config && showLoading}
            <div class="main-skeleton" role="status" aria-label={t("Loading settings")}>
              <span class="skel skel-title"></span>
              <span class="skel skel-line"></span>
              <span class="skel skel-line"></span>
              <div class="skel-grid">
                <span class="skel skel-field"></span>
                <span class="skel skel-field"></span>
                <span class="skel skel-field"></span>
                <span class="skel skel-field"></span>
              </div>
            </div>
          {:else if config}
            {#if section === "general"}
              <GeneralSettings />
            {:else if section === "appearance"}
              <AppearanceSettings />
            {:else if section === "themes"}
              <ThemesSettings />
            {:else if section === "models"}
              <ModelsSettings
                onOpenSearchProvider={(id) => {
                  selectSection("providers");
                  settings.providerTab = "search";
                  settings.selectedSearchProvider = id;
                }}
              />
            {:else if section === "providers"}
              {#if settings.providerTab === "models"}
                <ProviderEditor />
              {:else}
                <WebSearchEditor />
              {/if}
            {:else if section === "permissions"}
              <PermissionsSettings />
            {:else if section === "dictionary"}
              <DictionarySettings {dictionary} />
            {:else if section === "tools"}
              <ToolsSettings />
            {:else if section === "browser"}
              <BrowserSection />
            {:else if section === "mcp"}
              <McpSettings />
            {:else if section === "hooks"}
              <ServerSettings runs={hookRuns} />
            {:else if section === "skills"}
              <SkillsSettings />
            {:else if section === "modules"}
              <ModulesSettings />
            {:else if section === "about"}
              <AboutSettings />
            {/if}
          {/if}
        </div>

        {#if settings.runningTasks > 0}
          <div class="run-banner" role="status">
            <Icon name="spark" size={15} />
            <span> {t("Tasks in progress: {0}. Permissions apply to the next action; other settings apply to the next run.", [settings.runningTasks])} </span>
          </div>
        {/if}

        {#if !phone.current || confirmDiscard}
        <footer class="settings-foot">
          {#if confirmDiscard}
            <div class="discard-bar" role="alert">
              <span>{t("Close without saving?")}</span>
              <div class="discard-actions">
                <button
                  class="st-btn st-btn--quiet st-btn--sm"
                  type="button"
                  onclick={stay}
                > {t("Stay")} </button>
                <button class="st-btn st-btn--danger st-btn--sm" type="button" onclick={discardAndClose}> {t("Don't save")} </button>
              </div>
            </div>
          {:else}
            <div class="foot-message">
              {#if settings.error && config}
                <span class="st-error foot-error" role="alert">{settings.error}</span>
              {:else if settings.dirty && contextError}
                <span class="st-error foot-error" role="alert">{contextError}</span>
              {:else if settings.notice}
                <span class="foot-notice" role="status">
                  <Icon name="check" size={13} />
                  {settings.notice}
                </span>
              {:else if settings.modelWarning}
                <span class="st-error foot-error" role="status">{settings.modelWarning}</span>
              {:else if settings.dirty}
                <span class="st-hint">{t("Not saved")}</span>
              {/if}
            </div>
            <div class="foot-actions">
              <button class="st-btn st-btn--quiet" type="button" onclick={requestClose}> {t("Close")} </button>
              {#if !selfSaving || settings.dirty}<button
                class="st-btn st-btn--primary"
                type="button"
                data-tooltip={saveTitle}
                disabled={!settings.canSave}
                onclick={() => settings.save()}
              >
                {settings.saving ? t("Saving…") : t("Save")}
              </button>{/if}
            </div>
          {/if}
        </footer>
        {/if}
      </div>
    </div>
  </dialog>

  <AddProviderModal />
  <ProviderProtectionConsent />
{/if}
