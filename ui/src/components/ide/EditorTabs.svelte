<script lang="ts">
  import { browser } from "../../lib/remote/state.svelte";
  import { tick } from "svelte";
  import { copyText } from "../../lib/clipboard.svelte";
  import { revealPath } from "../../lib/desktop";
  import { splitPath } from "../../lib/file-text";
  import { t } from "../../lib/i18n.svelte";
  import type { IdeWorkspace } from "../../lib/ide.svelte";
  import { isDirty } from "../../lib/ide-document";
  import { fileIcon } from "../../lib/ide/editor";
  import FloatingMenu from "../FloatingMenu.svelte";
  import { toast } from "../../lib/toast.svelte";
  import Icon from "../Icon.svelte";

  let {
    ide,
    reviewing,
    onSelect,
    onNewFile,
  }: {
    ide: IdeWorkspace;
    reviewing: boolean;
    onSelect: (path: string) => void;
    onNewFile?: () => void;
  } = $props();

  let strip: HTMLDivElement;
  let menu = $state<{ anchor: HTMLButtonElement; point?: { x: number; y: number } } | null>(null);
  let contextPath = $state("");

  $effect(() => {
    const path = ide.activePath;
    if (!path) return;
    void tick().then(() => strip?.querySelector<HTMLElement>(".editor-tab.active")
      ?.scrollIntoView({ block: "nearest", inline: "nearest" }));
  });

  function context(event: MouseEvent | KeyboardEvent, path: string): void {
    event.preventDefault();
    const button = (event.currentTarget as HTMLElement).closest(".editor-tab")?.querySelector<HTMLButtonElement>(".tab-name");
    if (!button) return;
    contextPath = path;
    menu = event instanceof MouseEvent
      ? { anchor: button, point: { x: event.clientX, y: event.clientY } }
      : { anchor: button };
  }

  function dismiss(): void {
    menu?.anchor.focus({ preventScroll: true });
    menu = null;
  }

  function keydown(event: KeyboardEvent, path: string): void {
    if (event.key === "ContextMenu" || (event.shiftKey && event.key === "F10")) {
      context(event, path);
      return;
    }
    if (!["ArrowLeft", "ArrowRight", "Home", "End"].includes(event.key)) return;
    event.preventDefault();
    const index = ide.tabs.findIndex((tab) => tab.path === path);
    const next =
      event.key === "Home"
        ? 0
        : event.key === "End"
          ? ide.tabs.length - 1
          : (index + (event.key === "ArrowRight" ? 1 : ide.tabs.length - 1)) % ide.tabs.length;
    const tab = ide.tabs[next];
    if (tab) {
      onSelect(tab.path);
      void tick().then(() =>
        strip.querySelector<HTMLButtonElement>(`[data-path="${CSS.escape(tab.path)}"]`)?.focus(),
      );
    }
  }

  function wheel(event: WheelEvent): void {
    if (Math.abs(event.deltaY) > Math.abs(event.deltaX) && strip.scrollWidth > strip.clientWidth) {
      event.preventDefault();
      strip.scrollLeft += event.deltaY;
    }
  }

  let dragging = "";
  function drop(path: string): void {
    if (!dragging || dragging === path) return;
    const tabs = ide.tabs.filter((tab) => tab.path !== dragging);
    const moved = ide.tabs.find((tab) => tab.path === dragging);
    if (moved) {
      tabs.splice(
        tabs.findIndex((tab) => tab.path === path),
        0,
        moved,
      );
      ide.tabs = tabs;
    }
    dragging = "";
  }
</script>

<div
  class="editor-tabs"
  hidden={!ide.tabs.length}
  role="tablist"
  tabindex="-1"
  aria-label={t("Open files")}
  bind:this={strip}
  onwheel={wheel}
  ondblclick={(event) => {
    if (event.target === strip) onNewFile?.();
  }}
>
  {#each ide.tabs as tab (tab.path)}
    {@const icon = fileIcon(tab.path)}
    {@const active = !reviewing && ide.activePath === tab.path}
    {@const dirty = isDirty(tab)}
    <div
      class="editor-tab"
      class:active
      class:is-dirty={dirty}
      role="presentation"
      oncontextmenu={(event) => context(event, tab.path)}
      onauxclick={(event) => {
        if (event.button === 1) {
          event.preventDefault();
          ide.close(tab.path);
        }
      }}
    >
      <button
        class="tab-name"
        type="button"
        role="tab"
        draggable="true"
        ondragstart={() => (dragging = tab.path)}
        ondragover={(event) => event.preventDefault()}
        ondrop={(event) => {
          event.preventDefault();
          drop(tab.path);
        }}
        aria-selected={active}
        aria-controls="ide-editor"
        tabindex={ide.activePath === tab.path ? 0 : -1}
        data-path={tab.path}
        data-tooltip={tab.path}
        onclick={() => onSelect(tab.path)}
        onkeydown={(event) => keydown(event, tab.path)}
      >
        <span class="file-tint" style:color={icon.color}><Icon name="file" size={14} /></span>
        <span class="tab-label">{splitPath(tab.path).name}</span>
        {#if ide.tabs.some((other) => other.path !== tab.path && splitPath(other.path).name === splitPath(tab.path).name)}
          <small>{splitPath(tab.path).dir}</small>
        {/if}
        {#if dirty}
          <span class="dirty" aria-label={t("Unsaved")}>●</span>
        {/if}
      </button>
      <button
        class="tab-close"
        type="button"
        data-tooltip={t("Close {0}", [tab.path])}
        aria-label={t("Close {0}", [tab.path])}
        onclick={() => ide.close(tab.path)}
      >
        <Icon name="x" size={12} />
      </button>
    </div>
  {/each}
</div>

{#if menu}
<FloatingMenu class="tab-menu ide-action-menu" role="menu" anchor={menu?.anchor ?? null} point={menu?.point}
  width={242} preferred="below" label={t("Actions for {0}", [contextPath])} onClose={() => menu = null}>
  <button role="menuitem" tabindex="-1"
    type="button"
    onclick={() => {
      dismiss();
      void copyText(contextPath);
    }}
  >
    <Icon name="copy" size={14} />{t("Copy path")}
  </button>
  {#if !browser}<button role="menuitem" tabindex="-1"
    type="button"
    onclick={() => {
      dismiss();
      void revealPath(contextPath).catch((error) =>
        toast.error(error instanceof Error ? error.message : String(error)),
      );
    }}
  >
    <Icon name="folder" size={14} />{t("Open in file manager")}
  </button>{/if}
  <div class="ide-menu-divider"></div>
  <button role="menuitem" tabindex="-1"
    type="button"
    onclick={() => {
      dismiss();
      ide.close(contextPath);
    }}
  >
    {t("Close")}
  </button>
  <button role="menuitem" tabindex="-1"
    type="button"
    disabled={ide.tabs.length < 2}
    onclick={() => {
      dismiss();
      ide.closeMany(ide.tabs.filter((tab) => tab.path !== contextPath).map((tab) => tab.path));
    }}
  >
    {t("Close others")}
  </button>
  <button role="menuitem" tabindex="-1"
    type="button"
    disabled={ide.tabs.at(-1)?.path === contextPath}
    onclick={() => {
      dismiss();
      const index = ide.tabs.findIndex((tab) => tab.path === contextPath);
      ide.closeMany(ide.tabs.slice(index + 1).map((tab) => tab.path));
    }}
  >
    {t("Close to the right")}
  </button>
  <button role="menuitem" tabindex="-1"
    type="button"
    onclick={() => {
      dismiss();
      ide.closeMany(ide.tabs.map((tab) => tab.path));
    }}
  >
    {t("Close all")}
  </button>
</FloatingMenu>
{/if}

<style>
  .file-tint {
    display: inline-flex;
    align-items: center;
    flex: none;
  }
  .tab-label {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  small {
    max-width: 140px;
    overflow: hidden;
    text-overflow: ellipsis;
    color: var(--muted);
    font-size: 11px;
  }
</style>
