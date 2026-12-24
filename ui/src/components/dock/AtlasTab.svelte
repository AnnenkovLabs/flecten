<script module lang="ts">
  import { AtlasPane } from "../../lib/atlas/pane";

  /** Panes that outlive their component: the tab moved, was renamed, or holds unsaved text. */
  const kept = new Map<string, AtlasPane>();
</script>

<script lang="ts">
  import { onMount, untrack } from "svelte";
  import type { AtlasSpace } from "../../lib/atlas/api";
  import type { Dock } from "../../lib/dock/dock.svelte";
  import { atlasTab } from "../../lib/dock/surface-id";
  import BoardView from "../atlas/BoardView.svelte";
  import Canvas from "../atlas/Canvas.svelte";
  import Notices from "../atlas/Notices.svelte";
  import Page from "../atlas/Page.svelte";
  import "../atlas/atlas.css";

  let { space, path, dock }: { space: string; path: string; dock: Dock; visible: boolean } = $props();

  const project = dock.run.info?.cwd;
  const key = (at: string) => JSON.stringify([project, space, at]);
  const held = untrack(() => kept.get(key(path)));
  const pane =
    held ?? untrack(() => new AtlasPane(dock.atlas, { space: space as AtlasSpace, path }));
  untrack(() => kept.delete(key(path)));
  pane.tabs = {
    open: (to, page) => dock.open(atlasTab(to, page)),
    close: () => dock.workspace.closeDockTab(atlasTab(space, path)),
  };
  const doc = $derived(pane.view === "doc" ? pane.doc : undefined);
  let root: HTMLDivElement;

  /** A project's page is only written while its project is the open one. */
  const writable = () => space !== "project" || dock.run.info?.cwd === project;
  const flush = () => {
    if (writable()) void pane.doc?.flush();
  };
  function focusout(event: FocusEvent): void {
    // Leaving the page saves it at once: the next click may switch the project.
    if (!(event.relatedTarget instanceof Node && root.contains(event.relatedTarget))) flush();
  }

  // A retitled page moved to another file: the tab follows it, with the buffer it has.
  $effect(() => {
    const now = pane.doc?.location.path;
    if (!now || now === path) return;
    untrack(() => {
      if (root.contains(document.activeElement)) pane.intent = "body";
      pane.target = { space: pane.target.space, path: now };
      kept.set(key(now), pane);
      dock.workspace.renameDockTab(atlasTab(space, path), atlasTab(space, now));
    });
  });

  async function release(id: ReturnType<typeof atlasTab>, at: string): Promise<void> {
    // Text that cannot be written stays in memory, and the tab comes back to say why.
    if (pane.doc && writable() && !(await pane.doc.flush())) {
      kept.set(at, pane);
      dock.open(id);
      return;
    }
    kept.delete(at);
    pane.stop();
  }

  onMount(() => {
    if (!held) void pane.start();
    window.addEventListener("pagehide", flush);
    return () => {
      window.removeEventListener("pagehide", flush);
      // Renamed: the next component already owns the pane.
      if (pane.target.path !== path) return;
      const id = atlasTab(space, path);
      if (dock.workspace.dockTabs.includes(id)) {
        flush();
        kept.set(key(path), pane);
      } else void release(id, key(path));
    };
  });
</script>

<div class="atlas-tab" onfocusout={focusout}>
  <div class="atlas" bind:this={root}>
    <Notices atlas={pane} />
    {#if pane.view === "board" && pane.boardReady}
      <BoardView atlas={pane} />
    {:else if doc}
      {#key doc}
        {#if doc.location.path.endsWith(".canvas")}<Canvas {doc} atlas={pane} />
        {:else}<Page {doc} atlas={pane} />{/if}
      {/key}
    {/if}
  </div>
</div>

<style>
  .atlas-tab { display: flex; flex: 1; width: 100%; height: 100%; min-width: 0; min-height: 0; overflow: hidden; container-type: inline-size; }
  .atlas { flex-direction: column; }
  /* The block handle sits 26px left of the text, so the gutter never drops under it. */
  @container (width < 600px) { .atlas { --at-gutter: 28px; } }
</style>
