<script lang="ts">
  import { t } from "../../lib/i18n.svelte";
  import type { NewSessionProject } from "../../lib/new-session";
  import Icon from "../Icon.svelte";
  import "./project-picker.css";

  interface Props {
    current: NewSessionProject | null;
    recent: NewSessionProject[];
    onSelect: (id: string) => void;
    onChooseFolder: () => void;
    onChooseProjectless: () => void;
  }

  let { current, recent, onSelect, onChooseFolder, onChooseProjectless }: Props = $props();

  let open = $state(false);
  let root: HTMLDivElement;
  let trigger: HTMLButtonElement;

  const currentName = $derived(current?.name ?? t("No project selected"));

  function toggle(): void {
    open = !open;
  }

  function select(id: string): void {
    open = false;
    if (id !== current?.id) onSelect(id);
  }

  function chooseFolder(): void {
    open = false;
    onChooseFolder();
  }

  function chooseProjectless(): void {
    open = false;
    onChooseProjectless();
  }

  function onDocumentClick(event: MouseEvent): void {
    if (!open || !root) return;
    if (event.target instanceof Node && root.contains(event.target)) return;
    open = false;
  }

  function onDocumentKeydown(event: KeyboardEvent): void {
    if (!open || event.key !== "Escape") return;
    event.preventDefault();
    event.stopPropagation();
    open = false;
    trigger?.focus();
  }
</script>

<svelte:document onclick={onDocumentClick} onkeydown={onDocumentKeydown} />

<div class="ns-picker" class:is-open={open} bind:this={root}>
  <button
    class="ns-picker-trigger"
    type="button"
    bind:this={trigger}
    aria-haspopup="true"
    aria-expanded={open}
    onclick={toggle}
  >
    <span class="ns-picker-icon" aria-hidden="true">
      <Icon name="folder" size={15} />
    </span>
    <span class="ns-picker-name" data-tooltip={currentName}>{currentName}</span>
    <span class="ns-picker-chevron" aria-hidden="true">
      <Icon name="chevron-down" size={12} />
    </span>
  </button>

  <div class="ns-picker-menu" class:is-open={open} inert={!open}>
    {#if recent.length > 1}<div class="ns-picker-head">{t("Recent projects")}</div>{/if}
    {#if recent.length > 0}
      <div class="ns-picker-list">
        {#each recent as project (project.id)}
          <button
            class="ns-picker-row"
            class:is-current={project.id === current?.id}
            type="button"
            aria-current={project.id === current?.id ? "true" : undefined}
            onclick={() => select(project.id)}
          >
            <Icon name="folder" size={14} />
            <span class="ns-picker-row-name" data-tooltip={project.name}>{project.name}</span>
            {#if project.id === current?.id}
              <span class="ns-picker-check" aria-hidden="true">
                <Icon name="check" size={12} />
              </span>
            {/if}
          </button>
        {/each}
      </div>
    {:else}
      <p class="ns-picker-empty">{t("No other projects yet")}</p>
    {/if}
    <div class="ns-picker-sep" role="separator"></div>
    <button class="ns-picker-choose" type="button" onclick={chooseFolder}>
      <Icon name="folder-plus" size={14} />
      <span>{t("Select folder")}</span>
    </button>
    {#if current}
      <button class="ns-picker-row ns-picker-clear" type="button" onclick={chooseProjectless}>
        <Icon name="x" size={14} />
        <span>{t("Without a project")}</span>
      </button>
    {/if}
  </div>
</div>
