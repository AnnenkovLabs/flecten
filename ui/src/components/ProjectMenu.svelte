<script lang="ts">
  import { copyText } from "../lib/clipboard.svelte";
  import { revealPath } from "../lib/desktop";
  import { t } from "../lib/i18n.svelte";
  import { browser } from "../lib/remote/state.svelte";
  import { toast } from "../lib/toast.svelte";
  import type { Project } from "../lib/types";
  import FloatingMenu from "./FloatingMenu.svelte";
  import Icon from "./Icon.svelte";

  interface Props {
    id: string;
    project: Project;
    anchor: HTMLElement | null;
    opener: HTMLElement | undefined;
    menuFocus?: "first" | "last";
    /** Set where the row itself has no button for a new task. */
    onNewTask?: ((project: Project) => void) | undefined;
    onMoveUp?: (() => void) | undefined;
    onMoveDown?: (() => void) | undefined;
    onProjectTrust?: ((project: Project) => void) | undefined;
    onRemoveProject?: ((project: Project) => void) | undefined;
    onClose: () => void;
    /** Closes the menu and gives the focus back. */
    close: () => void;
  }

  let {
    id, project, anchor, opener, menuFocus = "first", onNewTask, onMoveUp, onMoveDown,
    onProjectTrust, onRemoveProject, onClose, close,
  }: Props = $props();

  function pick(action: () => void): void {
    close();
    action();
  }

  function reveal(path: string): void {
    void revealPath(path).catch((error) => toast.error(error instanceof Error ? error.message : String(error)));
  }
</script>

<FloatingMenu {id} role="menu" class="project-menu" {anchor} label={t("Actions: {0}", [project.name])}
  menuOpener={opener} {menuFocus} width={260} maxHeight={346} preferred="below" align="end" {onClose}>
  <div class="sidebar-action-list">
    {#if onNewTask}
      <button type="button" role="menuitem" tabindex="-1" onclick={() => pick(() => onNewTask(project))}>
        <Icon name="edit" size={16} />{t("New task in {0}", [project.name])}
      </button>
    {/if}
    {#if project.path}
      {@const path = project.path}
      <p data-tooltip={path}>{path}</p>
      {#if !browser && !project.location}<button type="button" role="menuitem" tabindex="-1" onclick={() => pick(() => reveal(path))}>
        <Icon name="folder-open" size={16} />{t("Open in file manager")}
      </button>{/if}
      <button type="button" role="menuitem" tabindex="-1" onclick={() => pick(() => void copyText(path))}>
        <Icon name="copy" size={16} />{t("Copy path")}
      </button>
    {/if}
    {#if onMoveUp}
      <button type="button" role="menuitem" tabindex="-1" onclick={() => pick(onMoveUp)}>
        <Icon name="arrow-up" size={16} />{t("Move up")}
      </button>
    {/if}
    {#if onMoveDown}
      <button type="button" role="menuitem" tabindex="-1" onclick={() => pick(onMoveDown)}>
        <Icon name="arrow-down" size={16} />{t("Move down")}
      </button>
    {/if}
    <button type="button" role="menuitem" tabindex="-1" aria-haspopup="dialog" onclick={() => pick(() => onProjectTrust?.(project))}>
      <Icon name="key" size={16} />{t("Change project trust")}
    </button>
    {#if !browser && !project.location}<hr />
    <button type="button" role="menuitem" tabindex="-1" onclick={() => pick(() => onRemoveProject?.(project))}>
      <Icon name="x" size={16} />{t("Remove from sidebar")}
    </button>{/if}
  </div>
</FloatingMenu>
