<script lang="ts">
  import { t } from "../../lib/i18n.svelte";
  import { Editor, type JSONContent } from "@tiptap/core";
  import { closeHistory } from "@tiptap/pm/history";
  import { DOMSerializer } from "@tiptap/pm/model";
  import { EditorState, Selection, TextSelection } from "@tiptap/pm/state";
  import { onMount, untrack } from "svelte";
  import type { Attachment, MentionItem, SkillCommand } from "../../lib/composer/types";
  import type { HistoryDirection } from "../../lib/composer/prompt-history.svelte";
  import { PromptRoller } from "../../lib/composer/prompt-roll";
  import { SmoothCaretController } from "../../lib/composer/smooth-caret";
  import { type MentionSpan, type PromptSnapshot, promptDoc, promptSnapshot } from "../../lib/composer/prompt-document";
  import { promptMarkdown, voiceShare as shareOf } from "../../lib/composer/prompt-markdown";
  import { promptExtensions } from "../../lib/composer/prompt-schema";
  import { newline } from "../../lib/composer/prompt-keys";
  import { PROMPT_CLIPBOARD_TYPE } from "../../lib/composer/clipboard-type";
  import { copiedSelection } from "../../lib/composer/prompt-clipboard";
  import type { DropPoint } from "../../lib/composer/file-drop.svelte";
  import { pastePrompt } from "../../lib/composer/prompt-paste";
  import { decorateCommand } from "../../lib/composer/command-tag";
  import { decorateDictation } from "../../lib/composer/dictation-preview";
  import { openTag } from "../../lib/link-tags/open";
  import { insertTranscript } from "../../lib/voice";
  import "./prompt-editor.css";
  import "./prompt-rich.css";

  interface Props {
    id?: string;
    label?: string;
    value: string;
    mentions: MentionSpan[];
    /** The rich document behind `value`, set only when the text alone would lose something. */
    rich?: JSONContent | undefined;
    attachments?: readonly Attachment[];
    commands?: readonly SkillCommand[];
    placeholder: string;
    /** Words heard so far, drawn at the caret; they are not part of the text yet. */
    dictation?: string;
    menu?: "mention" | "slash" | undefined;
    oninput: () => void;
    onselection?: (() => void) | undefined;
    oninteract?: (() => void) | undefined;
    onkeydown: (event: KeyboardEvent) => void;
    onpaste: (event: ClipboardEvent) => void;
    onImageClick?: ((info: { path: string; label: string }) => void) | undefined;
  }
  let {
    id = "prompt", label = t("Message the agent"),
    value = $bindable(), mentions = $bindable(), rich = $bindable(), attachments = [], commands = [], placeholder, dictation = "", menu,
    oninput, onselection, oninteract, onkeydown, onpaste,
    onImageClick,
  }: Props = $props();
  const uid = $props.id();
  const blurInId = `${uid}-prompt-blur-in`;
  const blurOutId = `${uid}-prompt-blur-out`;
  /** Past this many characters the bound text follows a pause in typing, not every key. */
  const LARGE = 20_000;
  const SETTLE_MS = 250;
  let stage: HTMLDivElement;
  let host: HTMLDivElement;
  let caretEl: HTMLDivElement;
  let blurIn: SVGFEGaussianBlurElement;
  let blurOut: SVGFEGaussianBlurElement;
  let editor = $state<Editor | null>(null);
  let roller: PromptRoller | null = null;
  let smoothCaret: SmoothCaretController | null = null;
  let published: PromptSnapshot = { text: "", mentions: [] };
  let pending: ReturnType<typeof setTimeout> | undefined;
  let plainPaste = false;

  function bind(snapshot: PromptSnapshot): void {
    published = snapshot;
    value = snapshot.text;
    mentions = snapshot.mentions;
    rich = snapshot.doc;
  }

  function publish(): void {
    if (!editor) return;
    clearTimeout(pending);
    pending = undefined;
    bind(promptSnapshot(editor.state.doc));
  }

  /** A deferred publish still tells the composer, which saves the draft. */
  function settleNow(): void {
    if (settle()) oninput();
  }

  function markEmpty(current: Editor): void {
    const { doc } = current.state;
    const first = doc.firstChild;
    current.view.dom.dataset.empty = String(
      !dictation && doc.childCount === 1 && first?.type.name === "paragraph" && !first.childCount,
    );
  }

  function changed(current: Editor): void {
    roller?.cancel();
    markEmpty(current);
    clearTimeout(pending);
    if (current.state.doc.content.size < LARGE || !published.text) publish();
    else pending = setTimeout(settleNow, SETTLE_MS);
    oninput();
  }

  function copySelection(event: ClipboardEvent, cut = false): boolean {
    if (!editor || !event.clipboardData || editor.state.selection.empty) return false;
    const copied = copiedSelection(editor.state.selection);
    const holder = document.createElement("div");
    holder.append(DOMSerializer.fromSchema(editor.schema).serializeFragment(copied.content));
    for (const chip of holder.querySelectorAll<HTMLElement>("[data-mention]")) {
      chip.textContent = `@${chip.dataset.path}`;
    }
    for (const tag of holder.querySelectorAll("a.link-tag")) tag.textContent = tag.getAttribute("href");
    event.clipboardData.setData("text/plain", copied.text);
    event.clipboardData.setData("text/html", holder.innerHTML);
    event.clipboardData.setData(PROMPT_CLIPBOARD_TYPE, JSON.stringify({
      text: copied.text, mentions: copied.mentions, slice: copied.slice.toJSON(),
    }));
    event.preventDefault();
    if (cut) editor.commands.deleteSelection();
    return true;
  }

  onMount(() => {
    published = { text: value, mentions, doc: rich };
    editor = new Editor({
      element: host,
      extensions: promptExtensions,
      content: promptDoc(published).toJSON(),
      enableInputRules: false,
      enablePasteRules: false,
      editorProps: {
        decorations: (state) => decorateDictation(decorateCommand(state.doc, commands), state, dictation),
        attributes: {
          id, class: "prompt-editor prompt-rich", role: "textbox",
          "aria-label": label, "aria-multiline": "true",
          "aria-autocomplete": "list", "aria-haspopup": "listbox",
        },
        handleDOMEvents: {
          copy: (_view, event) => copySelection(event),
          cut: (_view, event) => copySelection(event, true),
          pointerdown: () => { oninteract?.(); return false; },
          click: (_view, event) => {
            if (!(event.target instanceof HTMLElement)) return false;
            // A named link in the prompt is text being written. A tag is one thing, so it opens.
            if (event.target.closest("a[href]")) event.preventDefault();
            if (openTag(event.target, event.ctrlKey || event.metaKey)) return true;
            if (!onImageClick) return false;
            const chip = event.target.closest<HTMLElement>('.prompt-mention[data-kind="image"]');
            const path = chip?.dataset.path;
            if (!chip || !path) return false;
            event.preventDefault();
            onImageClick({ path, label: chip.textContent?.trim() || "" });
            return true;
          },
          keydown: (_view, event) => {
            plainPaste = event.shiftKey && (event.ctrlKey || event.metaKey) && event.code === "KeyV";
            onkeydown(event);
            return event.defaultPrevented;
          },
          paste: (view, event) => {
            const data = event.clipboardData;
            if (!data) return false;
            const plain = plainPaste;
            plainPaste = false;
            if (!pastePrompt(view, data, { plain, attachments })) {
              onpaste(event);
              return event.defaultPrevented;
            }
            event.preventDefault();
            return true;
          },
          drop: (view, event) => {
            // Files are taken by the window.
            if (event.defaultPrevented) return true;
            // Text dragged in from another app goes through the same reading as a paste.
            const data = event.dataTransfer;
            const target = view.posAtCoords({ left: event.clientX, top: event.clientY });
            if (view.dragging || !data || !target) return false;
            view.dispatch(view.state.tr.setSelection(Selection.near(view.state.doc.resolve(target.pos))));
            pastePrompt(view, data, { plain: false, attachments });
            event.preventDefault();
            view.focus();
            return true;
          },
        },
        clipboardTextSerializer: (slice) => slice.content.textBetween(0, slice.content.size, "\n", (node) =>
          node.type.name === "mention" ? `@${String(node.attrs.path)}` : String(node.attrs.href ?? "")),
      },
      onUpdate: ({ editor: current }) => {
        changed(current);
        smoothCaret?.queue({ typing: true });
      },
      onSelectionUpdate: () => {
        if (onselection) onselection();
        else oninput();
        smoothCaret?.queue();
      },
      onFocus: () => smoothCaret?.queue({ snap: true }),
      onBlur: () => {
        settleNow();
        smoothCaret?.hide();
      },
    });
    smoothCaret = new SmoothCaretController({
      host: stage,
      caret: caretEl,
      editor: () => editor,
      isSuspended: () => stage.classList.contains("is-rolling"),
    });
    smoothCaret.attach(editor.view.dom);
    roller = new PromptRoller({
      stage,
      host,
      editor: () => editor?.view.dom ?? null,
      blurIn: () => blurIn ?? null,
      blurOut: () => blurOut ?? null,
      blurInId,
      blurOutId,
      onSettled: () => smoothCaret?.queue({ snap: true }),
    });
    return () => {
      settleNow();
      smoothCaret?.destroy();
      smoothCaret = null;
      roller?.cancel();
      roller = null;
      editor?.destroy();
    };
  });

  function replaceState(snapshot: PromptSnapshot, atEnd: boolean): void {
    if (!editor) return;
    clearTimeout(pending);
    pending = undefined;
    published = snapshot;
    // A controlled replacement starts a new draft. Undo must not resurrect a sent message.
    const { schema, plugins } = editor.state;
    const doc = schema.nodeFromJSON(promptDoc(snapshot).toJSON());
    editor.view.updateState(EditorState.create({
      schema, plugins, doc, ...(atEnd ? { selection: Selection.atEnd(doc) } : {}),
    }));
    markEmpty(editor);
  }

  $effect(() => {
    void commands;
    void dictation;
    // Commands and dictated words arrive apart from the text: what they draw is drawn again.
    untrack(() => {
      if (!editor) return;
      editor.view.updateState(editor.state);
      markEmpty(editor);
      smoothCaret?.queue();
    });
  });

  $effect(() => {
    if (!editor) return;
    const next = { text: value, mentions, doc: rich };
    // The bound values are ours unless somebody else set them.
    if (next.text !== published.text || JSON.stringify(next.mentions) !== JSON.stringify(published.mentions)) {
      replaceState(next, false);
      smoothCaret?.queue({ snap: true });
    }
    editor.view.dom.dataset.placeholder = placeholder;
    markEmpty(editor);
    if (menu) {
      const list = host.closest(".composer, .kb-composer")?.querySelector(".lh-menu:not([inert])");
      editor.view.dom.setAttribute("aria-controls", list?.id || `${menu}-menu`);
    } else {
      editor.view.dom.removeAttribute("aria-controls");
      editor.view.dom.removeAttribute("aria-activedescendant");
    }
  });

  /** Publishes typing that is still waiting for a pause, and says whether there was any. */
  export function settle(): boolean {
    const waiting = pending !== undefined;
    if (waiting) publish();
    return waiting;
  }
  /** The document as it is now, also published to the bound values. */
  export function flush(): PromptSnapshot {
    publish();
    return published;
  }
  export function voiceShare(): number {
    return editor ? shareOf(promptMarkdown(editor.state.doc)) : 0;
  }
  export function insertNewline(): void {
    if (editor) newline(editor.state, editor.view.dispatch);
  }
  /** At once: the command of the editor waits for a frame, and a late one takes the focus from what was opened since. */
  export function focus(): void { editor?.view.focus(); }

  /** The text of the block under the caret, up to the caret. A chip counts as one character. */
  export function before(): string {
    if (!editor) return "";
    const at = editor.state.selection.$from;
    return at.parent.textBetween(0, at.parentOffset, "\n", "\ufffc");
  }
  /** Changes whenever the content does. */
  export function content(): unknown { return editor?.state.doc; }

  /** Replaces from `start`, an index into `before()`, up to the caret. */
  export function replaceBefore(start: number, text: string): void {
    if (!editor) return;
    const { selection } = editor.state;
    editor.view.dispatch(editor.state.tr.insertText(text, selection.$from.start() + start, selection.from));
  }

  export function insertMention(start: number, item: MentionItem): void {
    if (!editor) return;
    const selection = editor.state.selection;
    const from = selection.$from.start() + start;
    editor.view.dispatch(closeHistory(editor.state.tr));
    editor.chain().focus().insertContentAt({ from, to: selection.to }, [
      { type: "mention", attrs: { path: item.path, kind: item.kind, context: item.context, label: item.label } },
      { type: "text", text: " " },
    ]).run();
    editor.view.dispatch(closeHistory(editor.state.tr));
  }

  export function insertImages(items: MentionItem[]): void {
    if (!editor || !items.length) return;
    editor.view.dispatch(closeHistory(editor.state.tr));
    editor.chain().focus().insertContent(items.flatMap((item) => [
      { type: "mention", attrs: { path: item.path, kind: "image", label: item.label } },
      { type: "text", text: " " },
    ])).run();
    editor.view.dispatch(closeHistory(editor.state.tr));
  }

  /** Puts the caret where files were dropped, when that is inside the text. */
  export function caretAt({ x, y }: DropPoint): void {
    if (!editor) return;
    const { left, right, top, bottom } = editor.view.dom.getBoundingClientRect();
    if (x < left || x > right || y < top || y > bottom) return;
    const target = editor.view.posAtCoords({ left: x, top: y });
    if (!target) return;
    const { tr, doc } = editor.state;
    editor.view.dispatch(tr.setSelection(Selection.near(doc.resolve(target.pos))));
  }

  export function removeImage(path: string): void {
    if (!editor) return;
    const { tr, doc } = editor.state;
    doc.descendants((node, pos) => {
      if (node.type.name === "mention" && node.attrs.kind === "image" && node.attrs.path === path)
        tr.delete(tr.mapping.map(pos), tr.mapping.map(pos + node.nodeSize));
    });
    if (tr.docChanged) editor.view.dispatch(tr);
  }

  export function replaceImagePath(oldPath: string, newPath: string): void {
    if (!editor || oldPath === newPath) return;
    const { tr, doc } = editor.state;
    let changed = false;
    doc.descendants((node, pos) => {
      if (node.type.name === "mention" && node.attrs.kind === "image" && node.attrs.path === oldPath) {
        tr.setNodeMarkup(pos, undefined, { ...node.attrs, path: newPath });
        changed = true;
      }
    });
    if (changed) editor.view.dispatch(tr);
  }

  /** Puts a transcript at the caret and remembers, invisibly, that voice wrote it. */
  export function insertDictation(transcript: string): void {
    if (!editor) return;
    const { state } = editor;
    const { from } = state.selection;
    const at = state.selection.$from;
    const head = before();
    const tail = at.parent.textBetween(at.parentOffset, at.parent.content.size, "\n", "\ufffc");
    const clean = transcript.trim();
    if (!clean) return;
    const merged = insertTranscript(head + tail, head.length, clean).text;
    const piece = merged.slice(head.length, merged.length - tail.length);
    const offset = piece.indexOf(clean);
    const marks = state.schema.marks.dictated!.removeFromSet(state.storedMarks ?? at.marks());
    const spoken = at.parent.type.spec.code ? [] : state.schema.marks.dictated!.create().addToSet(marks);
    const nodes = [
      { text: piece.slice(0, offset), marks },
      { text: clean, marks: spoken },
      { text: piece.slice(offset + clean.length), marks },
    ].filter((part) => part.text).map((part) => state.schema.text(part.text, part.marks));
    const tr = closeHistory(state.tr).replaceWith(from, state.selection.to, nodes);
    tr.setSelection(TextSelection.create(tr.doc, from + offset + clean.length));
    editor.view.dispatch(tr.scrollIntoView());
  }

  export function isAtBoundary(direction: HistoryDirection): boolean {
    if (!editor) return false;
    const { selection, doc } = editor.state;
    if (!selection.empty) return false;
    const edge = direction === "up" ? Selection.atStart(doc) : Selection.atEnd(doc);
    if (selection.$from.start() !== edge.$from.start()) return false;
    try {
      return editor.view.endOfTextblock(direction);
    } catch {
      // Without layout, only a logical line break tells.
      const { parent, parentOffset } = selection.$from;
      const rest = direction === "up" ? parent.textContent.slice(0, parentOffset) : parent.textContent.slice(parentOffset);
      return !rest.includes("\n");
    }
  }

  export function replaceWithRoll(next: PromptSnapshot, direction: HistoryDirection): void {
    if (!editor) {
      bind(next);
      return;
    }
    // Cloning a huge document for the animation would cost more than the animation is worth.
    const small = editor.state.doc.content.size < LARGE && next.text.length < LARGE;
    const snapshot = small ? (roller?.prepareSnapshot() ?? null) : null;
    replaceState(next, true);
    bind(next);
    editor.view.dom.scrollTop = editor.view.dom.scrollHeight;
    smoothCaret?.hide();
    roller?.play(direction, snapshot);
    if (!snapshot) smoothCaret?.queue({ snap: true });
  }

  export function cancelRoll(): void {
    roller?.cancel();
    smoothCaret?.queue({ snap: true });
  }
</script>

<div class="prompt-stage" bind:this={stage}>
  <svg class="prompt-motion-svg" xmlns="http://www.w3.org/2000/svg" aria-hidden="true" focusable="false">
    <defs>
      <filter id={blurInId} x="-10%" y="-90%" width="120%" height="280%" color-interpolation-filters="sRGB">
        <feGaussianBlur bind:this={blurIn} in="SourceGraphic" stdDeviation="0 0" />
      </filter>
      <filter id={blurOutId} x="-10%" y="-90%" width="120%" height="280%" color-interpolation-filters="sRGB">
        <feGaussianBlur bind:this={blurOut} in="SourceGraphic" stdDeviation="0 0" />
      </filter>
    </defs>
  </svg>
  <div class="prompt-host" bind:this={host}></div>
  <div class="prompt-caret" aria-hidden="true" bind:this={caretEl}></div>
</div>
