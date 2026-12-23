<script lang="ts">
  import { redo, redoDepth, undo, undoDepth } from "@codemirror/commands";
  import { HugeiconsIcon } from "@hugeicons/svelte";
  import { inCode, type Kind, linePrefix, turnInto } from "../../../lib/atlas/editor-blocks";
  import type { EditorTools } from "../../../lib/atlas/editor-chrome.svelte";
  import { type EditorIcon, icons } from "../../../lib/atlas/editor-icons";
  import { applyMark, type InlineMark, linkAt, markOn } from "../../../lib/atlas/editor-inline";
  import { basic, insertions } from "../../../lib/atlas/editor-slash";
  import { t } from "../../../lib/i18n.svelte";
  import { modLabel } from "../../../lib/platform";
  import EditorMenu, { type MenuItem } from "./EditorMenu.svelte";
  import LinkField from "./LinkField.svelte";

  let { tools }: { tools: EditorTools } = $props();
  let bar: HTMLDivElement;
  let menu = $state.raw<{ anchor: HTMLElement; label: string; items: MenuItem[] }>();
  let linkButton = $state<HTMLButtonElement>();

  const marks: { name: InlineMark; label: () => string; icon: EditorIcon; key: string }[] = [
    { name: "StrongEmphasis", label: () => t("Bold"), icon: "bold", key: "B" },
    { name: "Emphasis", label: () => t("Italic"), icon: "italic", key: "I" },
    { name: "Strikethrough", label: () => t("Strikethrough"), icon: "strike", key: "Shift+X" },
    { name: "InlineCode", label: () => t("Code"), icon: "code", key: "E" },
  ];
  const lists: { kind: Kind; label: () => string; icon: EditorIcon }[] = [
    { kind: "todo", label: () => t("To-do list"), icon: "todo" },
    { kind: "bullet", label: () => t("Bulleted list"), icon: "bullet" },
    { kind: "number", label: () => t("Numbered list"), icon: "number" },
  ];

  const current = $derived(tools.state);
  const at = $derived.by(() => {
    const { head } = current.selection.main;
    const code = inCode(current, head);
    const prefix = linePrefix(current, current.doc.lineAt(head)).kind;
    const kind: Kind = prefix === "h4" || prefix === "h5" || prefix === "h6" ? "h3" : prefix;
    return {
      code,
      kind,
      off: code || tools.cell,
      marks: marks.map((m) => markOn(current, m.name)),
      link: !!linkAt(current),
      undo: undoDepth(current) > 0,
      redo: redoDepth(current) > 0,
    };
  });
  const style = $derived(basic.find((b) => b.kind === at.kind)?.label ?? "Text");

  function turn(kind: Kind) {
    const { view } = tools;
    const { from, to } = view.state.selection.main;
    const changes = view.state.changes(turnInto(view.state, from, to, kind));
    view.dispatch({ changes, selection: view.state.selection.map(changes, 1), userEvent: "input.format" });
    view.focus();
  }
  function mark(name: InlineMark, sample: string) {
    const { view } = tools;
    view.dispatch({ ...applyMark(view.state, name, sample), userEvent: "input.format" });
    view.focus();
  }
  function history(command: typeof undo) {
    command(tools.view);
    tools.view.focus();
  }
  function styles(anchor: HTMLElement) {
    menu = {
      anchor,
      label: t("Text style"),
      items: basic.map((b) => ({
        label: t(b.label), icon: b.icon, look: b.kind, checked: b.kind === at.kind, run: () => turn(b.kind),
      })),
    };
  }
  function insert(anchor: HTMLElement) {
    menu = {
      anchor,
      label: t("Insert"),
      items: insertions(tools.host).map((i) => ({ label: i.label, icon: i.icon, run: () => i.run(tools.view) })),
    };
  }
  function closeMenu() {
    menu = undefined;
    setTimeout(() => {
      if (document.activeElement === document.body || bar?.contains(document.activeElement)) tools.view.focus();
    });
  }

  // One tab stop for the whole bar; arrows move inside it.
  const buttons = () => [...bar.querySelectorAll<HTMLButtonElement>("button:not(:disabled)")];
  function stop(keep: Element | undefined) {
    for (const button of bar.querySelectorAll("button")) button.tabIndex = button === keep ? 0 : -1;
  }
  $effect(() => {
    void at;
    stop(buttons().find((b) => b.tabIndex === 0) ?? buttons()[0]);
  });
  function keydown(event: KeyboardEvent) {
    const all = buttons();
    const index = all.indexOf(document.activeElement as HTMLButtonElement);
    if (event.key === "Escape") tools.view.focus();
    else if (event.key === "ArrowRight") all[(index + 1) % all.length]?.focus();
    else if (event.key === "ArrowLeft") all.at(index - 1)?.focus();
    else if (event.key === "Home") all[0]?.focus();
    else if (event.key === "End") all.at(-1)?.focus();
    else return;
    event.preventDefault();
    event.stopPropagation();
  }
</script>

{#snippet tool(label: string, icon: EditorIcon, run: () => void, off: boolean, pressed?: boolean, key?: string)}
  <button type="button" class="tool" aria-label={label} aria-pressed={pressed} disabled={off}
    data-tooltip={key ? `${label} ${modLabel}+${key}` : label}
    onmousedown={(e) => e.preventDefault()} onclick={run}>
    <HugeiconsIcon icon={icons[icon]} size={16} strokeWidth={1.8} aria-hidden="true" />
  </button>
{/snippet}

<!-- svelte-ignore a11y_interactive_supports_focus (Its buttons take the focus.) -->
<div class="toolbar" role="toolbar" aria-label={t("Text formatting")} bind:this={bar} onkeydown={keydown}
  onfocusin={(e) => stop(e.target as Element)}>
  <div class="group">
    {@render tool(t("Undo"), "undo", () => history(undo), !at.undo, undefined, "Z")}
    {@render tool(t("Redo"), "redo", () => history(redo), !at.redo, undefined, "Shift+Z")}
  </div>
  <button type="button" class="tool style" aria-haspopup="menu" aria-label={`${t("Text style")}: ${at.code ? t("Code") : t(style)}`}
    data-tooltip={t("Text style")} disabled={at.off} onmousedown={(e) => e.preventDefault()}
    onclick={(e) => styles(e.currentTarget)}>
    <span>{at.code ? t("Code") : t(style)}</span>
    <HugeiconsIcon icon={icons.down} size={12} aria-hidden="true" />
  </button>
  <div class="group">
    {#each marks as m, i (m.name)}
      {@render tool(m.label(), m.icon, () => mark(m.name, m.label()), at.off, at.marks[i], m.key)}
    {/each}
    <button bind:this={linkButton} type="button" class="tool" aria-label={t("Link")} aria-pressed={at.link}
      aria-haspopup="dialog" data-tooltip={`${t("Link")} ${modLabel}+K`} disabled={at.off}
      onmousedown={(e) => e.preventDefault()} onclick={() => (tools.linking = true)}>
      <HugeiconsIcon icon={icons.link} size={16} strokeWidth={1.8} aria-hidden="true" />
    </button>
  </div>
  <div class="group">
    {#each lists as list (list.kind)}
      {@render tool(list.label(), list.icon, () => turn(at.kind === list.kind ? "text" : list.kind), at.off, at.kind === list.kind)}
    {/each}
  </div>
  <button type="button" class="tool insert" aria-haspopup="menu" disabled={at.off}
    onmousedown={(e) => e.preventDefault()} onclick={(e) => insert(e.currentTarget)}>
    <HugeiconsIcon icon={icons.plus} size={16} strokeWidth={1.8} aria-hidden="true" />{t("Insert")}
  </button>
</div>
{#if menu}
  <EditorMenu anchor={menu?.anchor ?? null} label={menu?.label ?? ""} items={menu?.items ?? []} close={closeMenu} />
{/if}
{#if tools.linking && linkButton}
  <LinkField {tools} anchor={linkButton} />
{/if}

<style>
  .toolbar { display: flex; align-items: center; gap: 10px; }
  .group { display: flex; align-items: center; gap: 1px; }
  .tool {
    display: flex; flex: none; align-items: center; justify-content: center; gap: 6px;
    min-width: 28px; height: 28px; border-radius: calc(6px * var(--round)); font-size: 13px; color: var(--text-2); white-space: nowrap;
    transition: background-color 120ms, color 120ms, opacity 120ms;
  }
  .tool:hover:not(:disabled) { background: var(--raised-hover); color: var(--text); }
  .tool:active:not(:disabled) { transform: scale(0.96); }
  .tool:disabled { opacity: 0.35; }
  .tool[aria-pressed="true"] { background: color-mix(in srgb, var(--primary) 18%, transparent); color: var(--accent-text); }
  .style { justify-content: space-between; min-width: 108px; padding: 0 8px; color: var(--text); }
  .insert { padding: 0 8px 0 6px; color: var(--text); }
  @media (pointer: coarse), (width < 720px) {
    .tool { min-width: 44px; height: 44px; }
  }
  @media (prefers-reduced-motion: reduce) { .tool { transition: none; } .tool:active:not(:disabled) { transform: none; } }
</style>
