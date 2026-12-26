<script lang="ts">
  import { browser } from "../../lib/remote/state.svelte";
  import { tick } from "svelte";
  import { openFolders } from "../../lib/computers/folder-browser.svelte";
  import { computers } from "../../lib/computers/store.svelte";
  import { t } from "../../lib/i18n.svelte";
  import { themeState } from "../../lib/theme.svelte";
  import type { NewSessionProject } from "../../lib/new-session";
  import Icon from "../Icon.svelte";
  import "./project-picker.css";

  interface Props {
    current: NewSessionProject | null;
    recent: NewSessionProject[];
    onSelect: (project: NewSessionProject) => void;
    onChooseFolder: () => void;
    onChooseProjectless: () => void;
  }

  let { current, recent, onSelect, onChooseFolder, onChooseProjectless }: Props = $props();

  let open = $state(false);
  let root: HTMLDivElement;
  let trigger: HTMLButtonElement;
  let panel: HTMLDivElement;
  const id = $props.id();

  const computerName = (project: NewSessionProject) => computers.find(project.location)?.name;
  const currentName = $derived(
    current ? [current.name, computerName(current)].filter(Boolean).join(", ") : t(themeState.current === "flexure" ? "Without a project" : "No project selected"),
  );

  /** The other computer of a folder while it cannot open anything. */
  function away(project: NewSessionProject) {
    const computer = computers.find(project.location);
    return computer && computer.status !== "online" ? computer : undefined;
  }

  function choices(): HTMLButtonElement[] {
    return Array.from(panel.querySelectorAll<HTMLButtonElement>("button"));
  }

  function show(last = false): void {
    open = true;
    void tick().then(() => {
      if (open) choices().at(last ? -1 : 0)?.focus();
    });
  }

  function close(): void {
    open = false;
    trigger.focus({ preventScroll: true });
  }

  function select(project: NewSessionProject): void {
    if (away(project)) return;
    close();
    if (project.id !== current?.id) onSelect(project);
  }

  function chooseElsewhere(): void {
    close();
    openFolders();
  }

  function chooseFolder(): void {
    close();
    onChooseFolder();
  }

  function chooseProjectless(): void {
    close();
    onChooseProjectless();
  }

  function dismiss(event: Event): void {
    if (!open || !root) return;
    if (event.target instanceof Node && root.contains(event.target)) return;
    open = false;
  }

  function onKeydown(event: KeyboardEvent): void {
    if (event.isComposing || !root.contains(event.target as Node)) return;
    const { key } = event;
    if (!open) {
      if (key !== "ArrowDown" && key !== "ArrowUp") return;
      event.preventDefault();
      show(key === "ArrowUp");
      return;
    }
    if (key === "Escape") {
      event.preventDefault();
      event.stopPropagation();
      close();
      return;
    }
    const rows = choices();
    const index = rows.findIndex((row) => row === document.activeElement);
    let target: HTMLButtonElement | undefined;
    if (key === "ArrowDown") target = rows[index + 1] ?? rows[0];
    else if (key === "ArrowUp") target = rows[index - 1] ?? rows.at(-1);
    else if (key === "Home") target = rows[0];
    else if (key === "End") target = rows.at(-1);
    else return;
    event.preventDefault();
    target?.focus();
  }
</script>

<svelte:document onpointerdown={dismiss} onfocusin={dismiss} onkeydown={onKeydown} />

<div class="ns-picker" class:is-open={open} bind:this={root}>
  <button
    class="ns-picker-trigger"
    type="button"
    disabled={browser && !current && recent.length === 0 && !computers.any}
    bind:this={trigger}
    aria-controls={id}
    aria-expanded={open}
    onclick={() => open ? close() : show()}
  >
    <span class="ns-picker-icon" aria-hidden="true">
      <Icon name="folder" size={15} />
    </span>
    <span class="ns-picker-name" data-tooltip={open ? undefined : currentName}>{currentName}</span>
    <span class="ns-picker-chevron" aria-hidden="true">
      <Icon name="chevron-down" size={12} />
    </span>
  </button>

  <div class="ns-picker-menu inline-popover" role="group" aria-label={t("Recent projects")} {id} bind:this={panel} inert={!open}>
    {#if recent.length > 1}<div class="ns-picker-head">{t("Recent projects")}</div>{/if}
    {#if recent.length > 0}
      <div class="ns-picker-list">
        {#each recent as project (project.id)}
          {@const offline = away(project)}
          {@const computer = computerName(project)}
          <button
            class="ns-picker-row"
            class:is-current={project.id === current?.id}
            type="button"
            data-tooltip={offline ? t("{0} is offline", [offline.name]) : project.path}
            aria-current={project.id === current?.id ? "true" : undefined}
            aria-disabled={offline ? "true" : undefined}
            onclick={() => select(project)}
          >
            <Icon name="folder" size={14} />
            <span class="ns-picker-row-name">{project.name}</span>
            {#if computer}<span class="ns-picker-computer">{computer}</span>{/if}
            {#if project.id === current?.id}
              <span class="ns-picker-check" aria-hidden="true">
                <Icon name="check" size={12} />
              </span>
            {/if}
          </button>
        {/each}
      </div>
      <div class="ns-picker-sep" role="separator"></div>
    {/if}
    {#if !browser}<button class="ns-picker-choose" type="button" onclick={chooseFolder}>
      <Icon name="folder-plus" size={14} />
      <span>{t("Select folder")}</span>
    </button>{/if}
    {#if computers.any}<button class="ns-picker-choose" type="button" onclick={chooseElsewhere}>
      <Icon name="computer" size={14} />
      <span>{t("Folder on another computer")}</span>
    </button>{/if}
    {#if current}
      <button class="ns-picker-row ns-picker-clear" type="button" onclick={chooseProjectless}>
        <Icon name="x" size={14} />
        <span>{t("Without a project")}</span>
      </button>
    {/if}
  </div>
</div>
