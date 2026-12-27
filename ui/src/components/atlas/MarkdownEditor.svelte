<script lang="ts">
  import { onMount, untrack } from "svelte";
  import { editor } from "../../lib/atlas/editor";
  import { EditorTools } from "../../lib/atlas/editor-chrome.svelte";
  import type { AtlasStore } from "../../lib/atlas/store.svelte";
  import { t } from "../../lib/i18n.svelte";
  import { phone } from "../../lib/phone.svelte";
  import BlockHandle from "./editor/BlockHandle.svelte";
  import EditorMenu, { type MenuItem } from "./editor/EditorMenu.svelte";
  import "./editor/editor.css";

  let { atlas, text, change, file, placeholder, ask, share, subpage, picture, main = false }: {
    atlas: AtlasStore;
    text: string;
    change: (text: string) => void;
    file: string;
    placeholder?: string | undefined;
    ask?: ((selection: string) => void) | undefined;
    share?: ((selection: string, anchor: HTMLElement) => void) | undefined;
    subpage?: ((title: string) => Promise<string | undefined>) | undefined;
    picture?: ((file: File) => Promise<string | undefined>) | undefined;
    /** The page's own text: the toolbar acts on it. */
    main?: boolean;
  } = $props();

  let root = $state() as HTMLDivElement;
  let host: HTMLDivElement;
  let spot: HTMLSpanElement;
  let instance = $state.raw<ReturnType<typeof editor>>();
  let handle = $state<BlockHandle>();
  let menu = $state.raw<{ anchor: HTMLElement; label: string; items: MenuItem[] }>();
  let seen: unknown;
  let tools: EditorTools | undefined;

  export function focus() {
    instance?.view.dispatch({ selection: { anchor: 0 } });
    instance?.view.focus();
  }
  /** Writes a ready structure into the page, as one step that undo takes back. */
  export function fill(body: string, caret: number) {
    const view = instance?.view;
    if (!view) return;
    const changes = { from: 0, to: view.state.doc.length, insert: body };
    view.focus();
    view.dispatch({ changes, selection: { anchor: caret }, userEvent: "input" });
  }
  function cellFocus(target: EventTarget | null) {
    if (tools) tools.cell = target instanceof Element && !!target.closest(".at-table");
  }
  const openMenu = (anchor: HTMLElement, label: string, items: MenuItem[]) => {
    menu = { anchor, label, items };
  };
  function closeMenu() {
    menu = undefined;
    // Back to the text, unless the person clicked somewhere else.
    setTimeout(() => {
      const active = document.activeElement;
      if (active === document.body || root?.contains(active)) instance?.view.focus();
    });
  }
  // The handle moves with the pointer, so what opens from it needs an anchor that stays.
  function send(selection: string, button: HTMLElement) {
    const box = root.getBoundingClientRect();
    const from = button.getBoundingClientRect();
    Object.assign(spot.style, {
      left: `${from.left - box.left}px`, top: `${from.top - box.top}px`,
      width: `${from.width}px`, height: `${from.height}px`,
    });
    share?.(selection, spot);
  }

  onMount(() => {
    const created = editor(host, {
      root,
      file,
      text,
      placeholder,
      pages: () => atlas.pages,
      open: (target) => atlas.link(target),
      change: (value) => change(value),
      subpage,
      picture,
      menu: (anchor, items) => openMenu(anchor, anchor.getAttribute("aria-label") ?? "", items),
      blockMenu: () => void handle?.open(),
      link: () => { if (tools) tools.linking = true; },
      updated: () => {
        tools?.touch();
        if (!created || seen === created.view.state.doc) return;
        seen = created.view.state.doc;
        handle?.hide();
      },
    });
    seen = created.view.state.doc;
    instance = created;
    if (main) {
      tools = new EditorTools(created.view, { pages: () => atlas.pages, subpage });
      atlas.chrome.tools = tools;
    }
    return () => {
      if (atlas.chrome.tools === tools) atlas.chrome.tools = undefined;
      created.destroy();
    };
  });
  $effect(() => { const value = text; instance?.sync(value); });
  $effect(() => { atlas.pages; untrack(() => instance?.repaint()); });
</script>

<div class="editor" bind:this={root} aria-label={t("Page text")} role="group"
  onfocusin={e => cellFocus(e.target)} onfocusout={e => cellFocus(e.relatedTarget)}>
  <div bind:this={host}></div>
  <span class="spot" bind:this={spot} aria-hidden="true"></span>
  {#if instance && !phone.current}
    <BlockHandle bind:this={handle} view={instance.view} {root} held={!!menu} menu={openMenu} {ask}
      share={share ? send : undefined} />
  {/if}
  {#if menu}
    <!-- The menu outlives `menu` while it fades out. -->
    <EditorMenu anchor={menu?.anchor ?? null} label={menu?.label ?? ""} items={menu?.items ?? []} close={closeMenu} />
  {/if}
</div>

<style>
  .editor { position: relative; font: 400 16px/1.7 var(--font); color: color-mix(in srgb, var(--text) 90%, transparent); }
  .spot { position: absolute; pointer-events: none; }
</style>
