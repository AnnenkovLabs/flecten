<script lang="ts">
  import { t } from "../../../lib/i18n.svelte";
  import { tileHue } from "../../../lib/themes/flexure/tile";
  import type { Project } from "../../../lib/types";
  import Icon from "../../Icon.svelte";
  import ProjectMenu from "../../ProjectMenu.svelte";

  let { project, onNewTask, onProjectTrust, onRemoveProject }: {
    project: Project;
    onNewTask: (project: Project) => void;
    onProjectTrust?: ((project: Project) => void) | undefined;
    onRemoveProject?: ((project: Project) => void) | undefined;
  } = $props();

  const id = $props.id();
  let button = $state<HTMLButtonElement>();
  let open = $state(false);
  /** A chat outside of any folder has no project to act on. */
  const loose = $derived(project.projectRoot === null);

  function close(): void {
    open = false;
    button?.focus({ preventScroll: true });
  }
</script>

{#if loose}
  <span class="tile is-loose" aria-hidden="true"><Icon name="chat" size={14} /></span>
{:else}
  <button class="tile" type="button" bind:this={button} style:--hue={tileHue(project.name)}
    aria-label={t("Actions: {0}", [project.name])} aria-haspopup="menu" aria-expanded={open}
    data-tooltip={open ? undefined : (project.path ?? project.name)} onclick={() => (open ? close() : (open = true))}>
    {[...project.name][0]?.toUpperCase()}
  </button>
{/if}
{#if open}
  <ProjectMenu {id} {project} anchor={button ?? null} opener={button} {onNewTask} {onProjectTrust} {onRemoveProject}
    onClose={() => (open = false)} {close} />
{/if}

<style>
  .tile {
    position: relative;
    z-index: 1;
    display: grid;
    place-items: center;
    width: 24px;
    height: 24px;
    border-radius: 8px;
    background: linear-gradient(135deg, oklch(0.42 0.09 var(--hue)), oklch(0.27 0.055 var(--hue)));
    color: oklch(0.92 0.06 var(--hue));
    font-size: 12px;
    font-weight: 700;
    line-height: 1;
    transition: filter 150ms;
  }

  .tile.is-loose {
    background: color-mix(in srgb, var(--text) 9%, transparent);
    color: var(--muted);
    pointer-events: none;
  }

  button.tile:hover {
    filter: brightness(1.25);
  }
</style>
