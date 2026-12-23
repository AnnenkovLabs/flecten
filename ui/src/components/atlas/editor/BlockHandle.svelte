<script lang="ts">
  import { EditorView } from "@codemirror/view";
  import { HugeiconsIcon } from "@hugeicons/svelte";
  import { tick } from "svelte";
  import {
    type Block, blockAt, blocks, duplicateBlock, linePrefix, moveBlock, removeBlock, turnInto,
  } from "../../../lib/atlas/editor-blocks";
  import { icons } from "../../../lib/atlas/editor-icons";
  import { basic } from "../../../lib/atlas/editor-slash";
  import { t } from "../../../lib/i18n.svelte";
  import type { MenuItem } from "./EditorMenu.svelte";

  let { view, root, held, menu, ask, share }: {
    view: EditorView;
    root: HTMLElement;
    /** A menu is open: the handle stays where it is. */
    held: boolean;
    menu: (anchor: HTMLElement, label: string, items: MenuItem[]) => void;
    ask: ((selection: string) => void) | undefined;
    share: ((selection: string, anchor: HTMLElement) => void) | undefined;
  } = $props();

  let at = $state.raw<{ pos: number; top: number }>();
  let drop = $state<number>();
  let grip = $state<HTMLButtonElement>();
  let start: number | undefined;
  let dragged = false;
  let target: number | undefined;

  /** Middle of the first line of a block, relative to the editor. */
  function place(block: Block) {
    const info = view.lineBlockAt(block.from);
    const box = root.getBoundingClientRect();
    const first = view.coordsAtPos(linePrefix(view.state, view.state.doc.lineAt(block.from)).end, 1);
    const middle = first && first.bottom - first.top < 60
      ? (first.top + first.bottom) / 2
      : view.documentTop + info.top + 16;
    at = { pos: block.from, top: middle - box.top };
  }
  const under = (y: number) => blockAt(view.state, view.lineBlockAtHeight(y - view.documentTop).from);

  export function hide() { at = undefined; }
  /** Opens the menu of the block that holds the caret. */
  export async function open() {
    place(blockAt(view.state, view.state.selection.main.head));
    await tick();
    options();
  }

  function hover(event: PointerEvent) {
    if (held || start !== undefined) return;
    const box = view.contentDOM.getBoundingClientRect();
    const { clientX: x, clientY: y } = event;
    if (x < box.left - 60 || x > box.right || y < box.top || y > box.bottom) return hide();
    place(under(y));
  }
  function options() {
    if (!at || !grip) return;
    const block = blockAt(view.state, at.pos);
    const fixed = ["FencedCode", "CodeBlock", "Table", "HorizontalRule", "Empty"].includes(block.name);
    const items: MenuItem[] = [];
    if (!fixed)
      items.push({
        label: t("Turn into"), icon: "text",
        items: basic.map((b) => ({
          label: t(b.label), icon: b.icon, hint: b.hint,
          run: () => {
            // A list item and a heading change their first line, other blocks every line.
            const to = block.list || b.kind.startsWith("h") ? block.from : block.to;
            view.dispatch({ changes: turnInto(view.state, block.from, to, b.kind), userEvent: "input.format" });
          },
        })),
      });
    items.push({
      label: t("Duplicate"), icon: "copy",
      run: () => {
        const edit = duplicateBlock(view.state, block);
        view.dispatch({ changes: edit.changes, selection: { anchor: edit.anchor }, userEvent: "input" });
      },
    });
    if (ask)
      items.push({
        label: t("Ask agent"), icon: "brain",
        run: () => ask(view.state.sliceDoc(block.from, block.to)),
      });
    if (share)
      items.push({
        label: t("Send to line"), icon: "send",
        run: () => {
          const { from, to, empty } = view.state.selection.main;
          if (grip) share(empty ? view.state.sliceDoc(block.from, block.to) : view.state.sliceDoc(from, to), grip);
        },
      });
    items.push({
      label: t("Delete"), icon: "delete",
      run: () => {
        const edit = removeBlock(view.state, block);
        view.dispatch({ changes: edit.changes, selection: { anchor: edit.anchor }, userEvent: "delete" });
        hide();
      },
    });
    menu(grip, t("Block options"), items);
  }

  function press(event: PointerEvent) {
    if (event.button !== 0) return;
    start = event.clientY;
    dragged = false;
    (event.currentTarget as HTMLElement).setPointerCapture(event.pointerId);
  }
  function drag(event: PointerEvent) {
    if (start === undefined || !at) return;
    if (!dragged && Math.abs(event.clientY - start) < 5) return;
    dragged = true;
    const list = blocks(view.state);
    const block = under(event.clientY);
    let index = list.findIndex((b) => b.from >= block.from);
    if (index < 0) index = list.length;
    const from = view.lineBlockAt(block.from);
    const to = view.lineBlockAt(block.to);
    const after = event.clientY > view.documentTop + (from.top + to.bottom) / 2;
    target = after && list[index]?.from === block.from ? index + 1 : index;
    drop = view.documentTop + (after ? to.bottom : from.top) - root.getBoundingClientRect().top;
    view.dispatch({ effects: EditorView.scrollIntoView(block.from, { y: "nearest", yMargin: 60 }) });
  }
  function release() {
    if (dragged && at && target !== undefined) {
      const index = blocks(view.state).findIndex((b) => b.from === at?.pos);
      const edit = index < 0 ? undefined : moveBlock(view.state, index, target);
      if (edit) view.dispatch({ changes: edit.changes, selection: { anchor: edit.anchor }, userEvent: "move" });
      view.focus();
      hide();
    }
    cancel();
  }
  function cancel() {
    start = drop = target = undefined;
  }
</script>

<svelte:window onpointermove={hover} />

{#if at}
  <div class="handle" style:top="{at.top}px">
    <button bind:this={grip} type="button" class="grip" aria-label={t("Block options")}
      data-tooltip={t("Drag to move, click for options")} aria-haspopup="menu"
      onpointerdown={press} onpointermove={drag} onpointerup={release} onpointercancel={cancel}
      onclick={() => { if (!dragged) options(); }}>
      <HugeiconsIcon icon={icons.grip} size={15} aria-hidden="true" />
    </button>
  </div>
{/if}
{#if drop !== undefined}<div class="drop" style:top="{drop}px"></div>{/if}

<style>
  .handle { position: absolute; left: -26px; display: flex; transform: translateY(-50%); }
  button {
    display: grid; place-items: center; width: 20px; height: 24px; border-radius: calc(6px * var(--round)); color: var(--muted);
  }
  button:hover, button:focus-visible { background: var(--raised-hover); color: var(--text); }
  .grip { cursor: grab; touch-action: none; }
  .drop {
    position: absolute; left: 0; right: 0; height: 2px; margin-top: -1px;
    background: var(--primary); pointer-events: none;
  }
</style>
