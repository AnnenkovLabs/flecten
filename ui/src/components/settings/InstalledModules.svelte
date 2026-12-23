<script lang="ts">
  import { browser } from "../../lib/remote/state.svelte";
  import { t } from "../../lib/i18n.svelte";
  import type { ModulesSettingsStore } from "../../lib/settings/modules.svelte";
  import Icon from "../Icon.svelte";

  let { manager }: { manager: ModulesSettingsStore } = $props();
  let dragDepth = $state(0);
  const dragging = $derived(dragDepth > 0);

  function onDragEnter(event: DragEvent): void {
    event.preventDefault();
    dragDepth++;
  }
  function onDragOver(event: DragEvent): void {
    event.preventDefault();
    if (event.dataTransfer) event.dataTransfer.dropEffect = "copy";
  }
  function onDragLeave(event: DragEvent): void {
    event.preventDefault();
    dragDepth = Math.max(0, dragDepth - 1);
  }
  function onDrop(event: DragEvent): void {
    event.preventDefault();
    dragDepth = 0;
    const files = event.dataTransfer?.files;
    if (files && files.length > 0) void manager.installFromDrop(files);
  }
</script>

{#if !browser}<div
  class="st-card module-dropzone"
  class:is-dragging={dragging}
  role="region"
  aria-label={t("Install a custom module")}
  ondragenter={onDragEnter}
  ondragover={onDragOver}
  ondragleave={onDragLeave}
  ondrop={onDrop}
>
  <div class="dropzone-main">
    <span class="dropzone-icon"><Icon name="folder-plus" size={20} /></span>
    <div class="dropzone-copy">
      <strong>{dragging ? t("Drop module folder to install") : t("Install a custom module")}</strong>
      <p class="st-hint">{t("Choose a folder containing .flecten-module/module.json, or drop it here. New modules start turned off.")}</p>
    </div>
    <button
      class="st-btn st-btn--primary dropzone-pick"
      type="button"
      disabled={manager.locked}
      onclick={() => manager.pickAndInstall()}
    >
      <Icon name="folder-open" size={15} />
      {t("Choose folder")}
    </button>
  </div>
  <details class="st-details manual-path">
    <summary>{t("Or enter a folder path")}<Icon name="chevron-down" size={14} class="st-chevron" /></summary>
    <form
      class="manual-path-form"
      onsubmit={(event) => {
        event.preventDefault();
        if (manager.source.trim()) void manager.change({ operation: "install", path: manager.source });
      }}
    >
      <label class="st-field">
        <span class="st-label">{t("Module folder")}</span>
        <input class="st-input" bind:value={manager.source} placeholder="/path/to/module" spellcheck="false" />
      </label>
      <button class="st-btn st-btn--quiet" type="submit" disabled={manager.locked || !manager.source.trim()}>
        {t("Install")}
      </button>
    </form>
  </details>
</div>{/if}

<div class="module-list">
  {#each manager.snapshot.modules as module (module.path)}
    {@const hasInterface = module.contributions.styles > 0 || module.contributions.surfaces > 0}
    <article class="module-row">
      <div class="module-heading">
        <div class="module-title">
          <h3>{module.name}</h3>
          <span class="st-hint module-version">{module.version}</span>
          <span class="module-status" class:is-active={module.enabled}>
            {module.enabled
              ? module.platformScope === "project"
                ? t("Project service")
                : t("On demand")
              : t("Off")}
          </span>
        </div>
        <label class="st-switch module-toggle">
          <input
            type="checkbox"
            aria-label={t("Enable module {0}", [module.name])}
            checked={module.enabled}
            disabled={manager.locked}
            onchange={(event) => manager.toggle(module, event.currentTarget.checked)}
          />
          <span class="st-switch-track" aria-hidden="true"></span>
        </label>
      </div>
      {#if module.description}<p class="module-description">{module.description}</p>{/if}
      {#if module.platformScope}
        <p class="st-hint">
          {t("Native module code runs with the permissions of the agent process.")}
          {module.platformScope === "project"
            ? t("Project services start when this module and project are trusted.")
            : t("Session services start when the agent activates this module.")}
        </p>
      {/if}
      {#if module.capabilities.length}
        <p class="st-hint">{module.capabilities.join(" · ")}</p>
      {/if}
      <div class="module-footer">
        <details class="st-details">
          <summary>{t("Contents and location")}<Icon name="chevron-down" size={14} class="st-chevron" /></summary>
          <div class="st-details-body">
            <div class="module-path-row">
              <p class="st-mono">{module.path}</p>
              {#if !browser}<button class="st-btn st-btn--quiet st-btn--sm" type="button" onclick={() => manager.openFolder(module.path)}>
                {t("Open folder")}
              </button>{/if}
            </div>
            <p class="st-mono">SHA-256: {module.revision}</p>
            <dl>
              {#each Object.entries(module.contributions) as [name, count]}
                <div><dt>{name}</dt><dd>{count}</dd></div>
              {/each}
            </dl>
            {#each (manager.snapshot.services ?? []).filter((service) => service.owner === module.name) as service}
              <p class="st-mono">{service.mode}: {service.service}</p>
            {/each}
            {#if module.enabled && hasInterface}
              <label class="st-switch st-row">
                <span class="st-switch-copy">
                  <strong>{t("Use module interface")}</strong>
                  <span>{t("Interface changes can replace the entire app. Ctrl+Shift+F12 restores the native interface.")}</span>
                </span>
                <input
                  type="checkbox"
                  aria-label={t("Use module interface")}
                  checked={module.interfaceEnabled}
                  disabled={manager.locked}
                  onchange={(event) => manager.change({ operation: "interface", path: module.path, enabled: event.currentTarget.checked })}
                />
                <span class="st-switch-track" aria-hidden="true"></span>
              </label>
            {/if}
            {#if module.trusted}
              <label class="st-switch st-row">
                <span class="st-switch-copy">
                  <strong>{t("Reload local changes automatically")}</strong>
                  <span>{t("Development reload trusts future edits in this folder. Active chats apply them between agent turns.")}</span>
                </span>
                <input
                  type="checkbox"
                  aria-label={t("Reload local changes automatically")}
                  checked={module.development}
                  disabled={manager.locked}
                  onchange={(event) => manager.change({ operation: "development", path: module.path, enabled: event.currentTarget.checked })}
                />
                <span class="st-switch-track" aria-hidden="true"></span>
              </label>
            {/if}
          </div>
        </details>
        <button
          class="st-btn st-btn--quiet module-remove"
          type="button"
          disabled={manager.locked}
          onclick={() => manager.change({ operation: "remove", path: module.path })}
        >
          {t("Remove")}
        </button>
      </div>
    </article>
  {:else}
    {#if !browser}<p class="st-hint">{t("No modules installed. Add a module folder to get started.")}</p>{/if}
  {/each}
</div>

{#each manager.snapshot.errors as item}<p class="st-error">{item.path}: {item.message}</p>{/each}

<style>
  .module-dropzone {
    display: grid;
    gap: 12px;
    padding: 16px;
    border: 1px dashed var(--line);
    transition: border-color var(--t-touch) var(--ease), background var(--t-touch) var(--ease);
  }
  .module-dropzone.is-dragging {
    border-color: var(--primary);
    background: var(--raised);
  }
  .dropzone-main {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr) auto;
    gap: 14px;
    align-items: center;
  }
  .dropzone-icon {
    display: grid;
    place-items: center;
    width: 40px;
    height: 40px;
    border-radius: calc(10px * var(--round));
    background: var(--raised);
    color: var(--text-2);
  }
  .dropzone-copy {
    display: grid;
    gap: 4px;
    min-width: 0;
  }
  .dropzone-copy strong {
    font-size: 14px;
    font-weight: 600;
    color: var(--text);
  }
  .dropzone-copy p {
    margin: 0;
  }
  .dropzone-pick {
    white-space: nowrap;
  }
  .manual-path {
    margin: 0;
  }
  .manual-path-form {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto;
    gap: 10px;
    align-items: end;
    padding-top: 10px;
  }
  .module-list {
    display: grid;
    gap: 0;
  }
  .module-row {
    padding: 20px 0;
    border-bottom: 1px solid var(--line);
    display: grid;
    gap: 10px;
    min-width: 0;
  }
  .module-row h3,
  .module-row p {
    margin: 0;
    overflow-wrap: anywhere;
  }
  .module-row p {
    text-wrap: pretty;
  }
  .module-heading {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
  }
  .module-title {
    display: flex;
    align-items: baseline;
    gap: 10px;
    flex-wrap: wrap;
    min-width: 0;
  }
  .module-title h3 {
    font-size: 15px;
    text-wrap: balance;
  }
  .module-version {
    font-variant-numeric: tabular-nums;
  }
  .module-status {
    font-size: 12px;
    color: var(--muted);
  }
  .module-status.is-active {
    color: var(--success);
  }
  .module-toggle {
    min-height: 32px;
    gap: 0;
    flex: none;
  }
  .module-description {
    color: var(--text-2);
  }
  .module-footer {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: 12px;
    flex-wrap: wrap;
  }
  .module-footer .st-details {
    flex: 1 1 240px;
    margin: 0;
  }
  .module-remove {
    flex: none;
  }
  .module-path-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    flex-wrap: wrap;
  }
  .st-mono {
    overflow-wrap: anywhere;
  }
  dl {
    display: flex;
    flex-wrap: wrap;
    gap: 16px;
    margin: 8px 0;
    font-size: 12px;
  }
  dl div {
    display: flex;
    gap: 8px;
  }
  dd {
    margin: 0;
    font-variant-numeric: tabular-nums;
  }
  @media (max-width: 700px) {
    .dropzone-main {
      grid-template-columns: auto minmax(0, 1fr);
    }
    .dropzone-pick {
      grid-column: 1 / -1;
      justify-self: start;
    }
    .manual-path-form {
      grid-template-columns: minmax(0, 1fr);
    }
    .manual-path-form button {
      justify-self: start;
    }
  }
</style>
