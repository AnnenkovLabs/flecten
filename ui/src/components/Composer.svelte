<script lang="ts">
  import { serviceRecovery } from "../lib/run/service-recovery.svelte";
  import { t } from "../lib/i18n.svelte";
  import { onMount, tick } from "svelte";
  import { isModifier } from "../lib/platform";
  import { preferences } from "../lib/preferences.svelte";
  import { mentionedPaths, mentionEntries, type PickedFile } from "../lib/composer/attachments";
  import ComposerThemeChrome from "./themes/ComposerThemeChrome.svelte";
  import { resolveCommand } from "../lib/composer/commands";
  import { trackSlashCommand } from "../lib/telemetry";
  import type { Attachment, CommandItem, MentionItem, QueuedMessage, SendMode, SkillCommand } from "../lib/composer/types";
  import { attachDraftFiles } from "../lib/composer/attachment-draft";
  import { inlineImageMentions, imageTargetFromAttachment, imageTargetFromMention, replaceImageAttachment } from "../lib/composer/images";
  import type { ImageTarget } from "../lib/image-editor/types";
  import { VoiceInput } from "../lib/composer/voice-input.svelte";
  import type { ContextView } from "../lib/context-meter.svelte";
  import { describeDroppedFiles } from "../lib/desktop";
  import { rejectInvalidPrompt } from "../lib/prompt-limit";
  import { clearComposerDraft, composerDrafts, composerProject, writeComposerAttachments, writeComposerDraft } from "../lib/composer/drafts.svelte";
  import { mergePromptHistory, PromptHistoryNavigator, readPromptHistory, recordPromptHistory } from "../lib/composer/prompt-history";
  import { toast } from "../lib/toast.svelte";
  import type { ProviderInfo, ReasoningChoice } from "../lib/types";
  import type { ComposerEdit } from "../lib/message-types";
  import { COMPOSER_FOCUS_EVENT, consumeComposerFocus } from "../lib/ui-polish";
  import ComposerBar from "./ComposerBar.svelte";
  import PromptEditor from "./composer/PromptEditor.svelte";
  import type { MentionSpan } from "../lib/composer/prompt-document";
  import type { ContextReference } from "../lib/composer/context-types";
  import { pullRequestMention, resolveMention } from "../lib/composer/context-mentions";
  import { findMentionTrigger } from "../lib/composer/mention-query";
  import type { TwinView } from "../lib/run/twin-view.svelte";
  import AttachmentStrip from "./composer/AttachmentStrip.svelte";
  import ImageEditorModal from "./composer/ImageEditorModal.svelte";
  import MentionMenu from "./composer/MentionMenu.svelte";
  import QueueTray from "./composer/QueueTray.svelte";
  import SlashMenu from "./composer/SlashMenu.svelte";
  import VoiceGlow from "./composer/VoiceGlow.svelte";
  import Icon from "./Icon.svelte";
  import TwinWork from "./twin/TwinWork.svelte";
  import "./composer/composer-frame.css";

  interface Props {
    running: boolean;
    isTalker: boolean;
    stopping?: boolean;
    canContinue: boolean;
    controlCooldown: boolean;
    onContinue: () => void;
    focusToken: number;
    layout?: "dock" | "hero";
    placeholder?: string;
    context: ContextView;
    providers: ProviderInfo[];
    provider: string;
    model: string;
    reasoning: ReasoningChoice;
    variant?: string | undefined;
    queued: QueuedMessage[];
    sendMode: SendMode;
    files: string[];
    contexts?: MentionItem[];
    commands?: readonly SkillCommand[];
    historyPrompts?: readonly string[] | undefined;
    onRequestFiles: () => void;
    onPickAttachments: () => Promise<PickedFile[]>;
    onPasteImage: () => Promise<PickedFile | null>;
    onCommand: (name: string, args: string) => void;
    onCompact?: ((focus?: string) => void) | undefined;
    onModelSelect: (provider: string, model: string) => void;
    onReasoningChange: (value: ReasoningChoice) => void;
    onVariantChange: (value: string | undefined) => void;
    onSend: (text: string, mode: SendMode, attachments: string[], contexts: ContextReference[], images: ReturnType<typeof inlineImageMentions>) => boolean | void;
    onQueueSend: (id: string) => void;
    onQueueEdit: (id: string, text: string) => void;
    onQueueRemove: (id: string) => void;
    onSendModeChange: (mode: SendMode) => void;
    onStop: () => void;
    editing?: ComposerEdit | null | undefined;
    editBlocked?: boolean | undefined;
    onCancelEdit?: (() => void) | undefined;
    onSaveEdit?: ((text: string, attachments: string[], contexts: ContextReference[], retainedAttachments: string[], images: ReturnType<typeof inlineImageMentions>) => Promise<boolean>) | undefined;
    twin?: TwinView | undefined;
    twinEnabled?: boolean | undefined;
    onOpenTwin?: (() => void) | undefined;
    onOpenModels?: (() => void) | undefined;
  }

  let {
    running, isTalker, stopping = false, canContinue, controlCooldown, onContinue, focusToken,
    layout = "dock", placeholder = t("Message the agent…"), context, providers, provider, model,
    reasoning, variant, queued, sendMode, files, contexts = [], commands = [], historyPrompts = [],
    onRequestFiles, onPickAttachments, onPasteImage, onCommand, onCompact, onModelSelect,
    onReasoningChange, onVariantChange, onSend, onQueueSend, onQueueEdit, onQueueRemove, onSendModeChange,
    onStop, editing = null, editBlocked = false, onCancelEdit, onSaveEdit,
    twin, twinEnabled = false, onOpenTwin, onOpenModels,
  }: Props = $props();

  let text = $state("");
  let editor = $state<PromptEditor>();
  let mentions = $state<MentionSpan[]>([]);
  let form: HTMLFormElement;
  let mentionOpen = $state(false);
  let mentionQuery = $state("");
  let mentionStart = 0;
  let slashOpen = $state(false);
  let attachments = $state<Attachment[]>([]);
  let viewingImage = $state<ImageTarget | null>(null);
  let dropActive = $state(false);
  let draftTask = $state("");
  let insertedContext = 0;
  let savingEdit = $state(false);
  let editError = $state(false);
  let historyVersion = $state(0);
  const historyNav = new PromptHistoryNavigator();
  const activeDraft = $derived(editing?.key ?? composerDrafts.task);
  const historyEntries = $derived.by(() => {
    void historyVersion;
    void draftTask;
    return mergePromptHistory(readPromptHistory(composerProject()), historyPrompts);
  });
  const voice = $derived(new VoiceInput({
    text: () => text,
    caret: () => editor?.hasFocus() ? editor.caret() : null,
    apply: (next, caret) => {
      editor?.applyText(next, caret);
    },
  }));

  const canSend = $derived(!serviceRecovery.blocked && providers.length > 0 && (text.trim().length > 0 || attachments.length > 0));
  const showTwinPerch = $derived(Boolean(twin && layout === "dock" && (twin.latest || twinEnabled) && !mentionOpen && !slashOpen && !dropActive));
  const mentionItems = $derived([...pullRequestMention(mentionQuery), ...contexts, ...mentionEntries(files)]);
  const knownPaths = $derived(new Set(files));

  async function pickFiles(): Promise<void> {
    const task = activeDraft;
    attachFiles(task, await onPickAttachments());
  }

  function attachFiles(task: string, files: PickedFile[]): void {
    const current = task === draftTask && task === activeDraft;
    const next = attachDraftFiles(task, files, current ? { text, mentions, attachments, insertImages: (images) => editor?.insertImages(images) } : undefined);
    if (current) attachments = next;
  }

  function onDragOver(event: DragEvent): void {
    if (!event.dataTransfer?.types.includes("Files")) return;
    event.preventDefault();
    dropActive = true;
  }

  async function onDrop(event: DragEvent): Promise<void> {
    event.preventDefault();
    dropActive = false;
    const dropped = [...(event.dataTransfer?.files ?? [])];
    if (dropped.length === 0) return;
    const task = activeDraft;
    const { accepted, missing } = await describeDroppedFiles(dropped);
    attachFiles(task, accepted);
    if (missing > 0) toast.error(t("Some files could not be read. Attach them using the paperclip."));
  }

  async function onPaste(event: ClipboardEvent): Promise<void> {
    const pasted = [...(event.clipboardData?.files ?? [])];
    const hasImage = [...(event.clipboardData?.items ?? [])].some((item) => item.type.startsWith("image/"));
    if (pasted.length === 0 && !hasImage) return;
    event.preventDefault();
    const task = activeDraft;
    const { accepted } = await describeDroppedFiles(pasted);
    if (accepted.length > 0) {
      attachFiles(task, accepted);
      return;
    }
    const image = await onPasteImage();
    if (image) attachFiles(task, [image]);
    else if (hasImage) toast.error(t("Clipboard image format is not supported."));
  }

  $effect(() => {
    const task = activeDraft;
    if (task === draftTask) return;
    voice.cancel();
    draftTask = task;
    text = composerDrafts.values[task] ?? "";
    const saved = composerDrafts.documents[task];
    mentions = saved?.text === text ? saved.mentions : [];
    attachments = composerDrafts.attachments[task] ?? [];
    dropActive = false;
    closeMention();
    slashOpen = false;
    editError = false;
    historyNav.reset();
    editor?.cancelRoll();
    if (editing) void tick().then(() => editor?.focus());
  });

  $effect(() => {
    const insertion = composerDrafts.insertion;
    if (insertion === insertedContext) return;
    insertedContext = insertion;
    const saved = composerDrafts.documents[activeDraft];
    if (saved && saved.text !== text && activeDraft === draftTask) {
      text = saved.text;
      mentions = saved.mentions;
    }
  });

  $effect(() => {
    if (activeDraft !== draftTask) return;
    writeComposerDraft(text, mentions, draftTask);
    writeComposerAttachments(draftTask, attachments);
  });

  $effect(() => { if (focusToken > 0) editor?.focus(); });

  function focusTextarea(): void {
    if (editor) return editor.focus();
    requestAnimationFrame(() => editor?.focus());
  }

  onMount(() => {
    const onFocusRequest = (): void => {
      consumeComposerFocus();
      focusTextarea();
    };
    const blockNativeDrop = (event: DragEvent): void => {
      if (event.dataTransfer?.types.includes("Files")) event.preventDefault();
    };
    const onVoiceEscape = (event: KeyboardEvent): void => {
      if (event.key !== "Escape" || event.defaultPrevented || document.querySelector("dialog[open], :popover-open")) return;
      if (voice.active) { event.preventDefault(); voice.cancel(); }
      else if (editing) { event.preventDefault(); cancelEdit(); }
    };
    if (consumeComposerFocus()) void tick().then(focusTextarea);
    window.addEventListener(COMPOSER_FOCUS_EVENT, onFocusRequest);
    window.addEventListener("dragover", blockNativeDrop);
    window.addEventListener("drop", blockNativeDrop);
    window.addEventListener("keydown", onVoiceEscape);
    return () => {
      window.removeEventListener(COMPOSER_FOCUS_EVENT, onFocusRequest);
      window.removeEventListener("dragover", blockNativeDrop);
      window.removeEventListener("drop", blockNativeDrop);
      window.removeEventListener("keydown", onVoiceEscape);
      voice.dispose();
    };
  });

  $effect(() => { if (running) voice.cancel(); });

  function submit(event: SubmitEvent): void {
    event.preventDefault();
    if (!editing && !running && !voice.active && text.trim().length === 0 && attachments.length === 0) {
      if (canContinue && !controlCooldown) onContinue();
      return;
    }
    sendDraft(running ? sendMode : "queue");
  }

  function sendDraft(mode: SendMode, selection?: CommandItem): void {
    if (editing) { void saveEdit(); return; }
    if (voice.active || (!text.trim() && !attachments.length)) return;
    const slash = resolveCommand(text, commands, selection);
    if (slash) {
      const { command, args, prompt } = slash;
      slashOpen = false;
      if (command.source === "builtin" && !(command.name === "continue" && (args || running))) {
        text = "";
        mentions = [];
        writeComposerDraft("", [], draftTask);
        onCommand(command.name, args);
        return;
      }
      trackSlashCommand(command.source === "builtin" ? command.name : "custom");
      text = prompt;
    }
    if (providers.length === 0) return;
    const images = inlineImageMentions(mentions);
    if (rejectInvalidPrompt(text, images)) return;
    const paths = attachments.flatMap((attachment) => attachment.path ? [attachment.path] : []);
    for (const path of [...mentions.filter((mention) => mention.kind === "file" || mention.kind === "folder" || mention.kind === "image").map((mention) => mention.path), ...mentionedPaths(text, knownPaths)]) {
      if (!paths.includes(path)) paths.push(path);
    }
    if (onSend(text, mode, paths, mentions.flatMap((mention) => mention.context ? [mention.context] : []), images) === false) return;
    if (text.trim().length > 0) { recordPromptHistory(composerProject(), { text, mentions }); historyVersion += 1; }
    if (running && !isTalker) onSendModeChange(mode);
    historyNav.reset();
    editor?.cancelRoll();
    text = "";
    mentions = [];
    // Clear the saved draft now: the hero composer unmounts before its draft effect would run.
    clearComposerDraft(composerDrafts.task);
    attachments = [];
    closeMention();
    slashOpen = false;
    editor?.focus();
  }

  async function saveEdit(): Promise<void> {
    if (!editing || savingEdit || editBlocked || voice.active || !canSend || !onSaveEdit) return;
    const images = inlineImageMentions(mentions);
    if (rejectInvalidPrompt(text, images)) return;
    savingEdit = true;
    editError = false;
    const paths = attachments.flatMap((attachment) => attachment.path ? [attachment.path] : []);
    const retained = attachments.filter((attachment) => !attachment.path).map((attachment) => attachment.id);
    const references = mentions.flatMap((mention) => mention.context ? [mention.context] : []);
    for (const path of mentions.filter((mention) => mention.kind === "file" || mention.kind === "folder" || mention.kind === "image").map((mention) => mention.path)) if (!paths.includes(path)) paths.push(path);
    try { editError = !(await onSaveEdit(text, paths, references, retained, images)); }
    catch { editError = true; }
    finally { savingEdit = false; }
  }

  function cancelEdit(): void {
    if (savingEdit) return;
    voice.cancel();
    onCancelEdit?.();
    void tick().then(() => editor?.focus());
  }

  function closeMention(): void {
    mentionOpen = false;
    mentionQuery = "";
  }

  function updateComposerHints(): void {
    historyNav.reset();
    // Publish before navigation or teardown can replace the controlled editor.
    if (activeDraft === draftTask) writeComposerDraft(text, mentions, draftTask);
    if (!editing && text.startsWith("/") && !text.includes("\n")) {
      slashOpen = true;
      closeMention();
      return;
    }
    slashOpen = false;
    updateMention();
  }

  function updateSelectionHints(): void {
    if (!slashOpen) updateMention();
  }

  function stepHistory(event: KeyboardEvent): boolean {
    if (event.shiftKey || event.altKey || event.ctrlKey || event.metaKey) return false;
    if (event.key !== "ArrowUp" && event.key !== "ArrowDown") {
      if (historyNav.pinned && (event.key === "ArrowLeft" || event.key === "ArrowRight" || event.key === "Home" || event.key === "End")) historyNav.unpin();
      return false;
    }
    if (editing || voice.active || mentionOpen || slashOpen || !editor) return false;
    const direction = event.key === "ArrowUp" ? "up" : "down";
    if (!historyNav.canStep(direction, historyEntries, editor.isAtBoundary(direction))) {
      if (historyNav.pinned) historyNav.unpin();
      return false;
    }
    const next = historyNav.step(direction, historyEntries, { text, mentions });
    if (!next) return false;
    event.preventDefault();
    slashOpen = false;
    closeMention();
    editor.replaceWithRoll(next.snapshot.text, next.snapshot.mentions, next.direction);
    if (activeDraft === draftTask) writeComposerDraft(text, mentions, draftTask);
    return true;
  }

  function updateMention(): void {
    if (!editor) return;
    const match = findMentionTrigger(text, editor.caret(), mentions);
    if (!match) {
      closeMention();
      return;
    }
    mentionStart = match.start;
    mentionQuery = match.query;
    mentionOpen = true;
    if (files.length === 0) onRequestFiles();
  }

  async function selectMention(item: MentionItem): Promise<void> {
    const start = mentionStart;
    const task = activeDraft;
    const source = text;
    try {
      const resolved = await resolveMention(item);
      if (task === activeDraft && mentionOpen && source === text && start === mentionStart) editor?.insertMention(start, resolved);
      closeMention();
    } catch (error) { toast.error(error instanceof Error ? error.message : String(error)); }
  }

  function onKeydown(event: KeyboardEvent): void {
    if (event.isComposing || event.keyCode === 229) return;
    if (savingEdit) { event.preventDefault(); return; }
    if (event.key === "Escape" && voice.active) {
      event.preventDefault();
      event.stopPropagation();
      voice.cancel();
      return;
    }
    if (event.key === "Escape" && editing) {
      event.preventDefault();
      event.stopPropagation();
      cancelEdit();
      return;
    }
    if (event.key === "Escape" && running) {
      event.preventDefault();
      event.stopPropagation();
      if (!event.repeat) onStop();
      return;
    }
    if (stepHistory(event)) return;
    if (event.key !== "Enter" || event.shiftKey || event.altKey) return;
    if (providers.length === 0) {
      event.preventDefault();
      return;
    }
    if (preferences.sendShortcut === "modifier-enter" && !isModifier(event)) {
      event.preventDefault();
      editor?.insertNewline();
      return;
    }
    event.preventDefault();
    form.requestSubmit();
  }
</script>

<footer class="composer-wrap" data-harness-region="composer" class:is-hero={layout === "hero"}>
  <div class="composer-stack" class:has-twin-perch={showTwinPerch}>
    <QueueTray items={queued} onSend={onQueueSend} onEdit={onQueueEdit} onRemove={onQueueRemove} />
  <div class="composer-anchor">
    {#if twin && layout === "dock"}
      <TwinWork view={twin} enabled={twinEnabled} hidden={mentionOpen || slashOpen || dropActive} {onOpenTwin} {onOpenModels} />
    {/if}
    <ComposerThemeChrome placement="above" {running} hideCompanions={showTwinPerch || mentionOpen || slashOpen || dropActive} />
  <form class="composer" class:is-dropping={dropActive} class:is-editing={Boolean(editing)} aria-busy={savingEdit} inert={savingEdit} bind:this={form} onsubmit={submit}>
    <ComposerThemeChrome placement="inside" {running} onAddContext={() => void pickFiles()} />
    {#if editing}
      <div class="composer-edit-header"><span><Icon name="edit" size={14} />{t("Editing message")}</span><button class="composer-edit-cancel" type="button" disabled={savingEdit} onclick={cancelEdit}>{t("Cancel")}</button></div>
      {#if editError}<p class="composer-edit-error" role="alert">{t("Could not save this message. Your edit is still here. Try again.")}</p>{/if}
    {/if}
    {#if voice.active}
      <VoiceGlow stream={voice.stream} processing={voice.state === "processing"} />
    {/if}
    {#if dropActive}
      <span class="drop-hint">{t("Drop files to attach")}</span>
    {/if}
    {#if attachments.length > 0}
      <AttachmentStrip {attachments} disabled={savingEdit} onOpenImage={(entry) => (viewingImage = imageTargetFromAttachment(entry))} onRemove={(id) => (attachments = attachments.filter((entry) => entry.id !== id))} />
    {/if}
    {#if mentionOpen}
      <MentionMenu items={mentionItems} query={mentionQuery} onSelect={selectMention} onClose={closeMention} />
    {/if}
    {#if slashOpen}
      <SlashMenu query={text} {commands} onSelect={(item) => sendDraft(sendMode, item)} onClose={() => (slashOpen = false)} />
    {/if}
    {#if voice.active}
      <span class="sr-only voice-status" role="status">{voice.status}</span>
    {/if}
    {#key draftTask}
      <PromptEditor
        bind:this={editor}
        bind:value={text}
        bind:mentions {attachments}
        {placeholder}
        menu={mentionOpen ? "mention" : slashOpen ? "slash" : undefined}
        oninput={updateComposerHints}
        onselection={updateSelectionHints}
        oninteract={() => historyNav.unpin()}
        onkeydown={onKeydown}
        onpaste={(event) => void onPaste(event).catch((error) => toast.error(error instanceof Error ? error.message : String(error)))}
        ondragover={onDragOver}
        ondragleave={() => (dropActive = false)}
        ondrop={(event) => void onDrop(event)}
        onImageClick={({ path, label }) => (viewingImage = imageTargetFromMention(path, label))}
      />
    {/key}
    <ComposerBar
      editing={Boolean(editing)} editPending={savingEdit} {running} {isTalker} {stopping}
      {canContinue} controlCooldown={controlCooldown || (serviceRecovery.blocked && !running)} {onContinue}
      hasDraft={text.trim().length > 0 || attachments.length > 0}
      canSend={canSend && !voice.active && !savingEdit && (!editing || !editBlocked)}
      voiceSupported={voice.supported} voiceListening={voice.state === "listening"}
      voicePending={voice.state === "requesting" || voice.state === "processing"}
      voiceActive={voice.active} voiceStatus={voice.status} voiceProvider={voice.provider}
      onVoiceStart={() => voice.start()} onVoiceStop={() => voice.stop()} onVoiceCancel={() => voice.cancel()}
      {context} {onCompact} {providers} {provider} {model} {reasoning} {variant}
      onSend={(mode) => sendDraft(mode)} onAttach={() => void pickFiles()}
      {onModelSelect} {onReasoningChange} {onVariantChange} {onStop}
    />
  </form>
  </div>
  </div>
  {#if viewingImage}
    <ImageEditorModal
      target={viewingImage}
      onClose={() => (viewingImage = null)}
      onSave={(target, saved, previewUrl) => {
        if (target.attachmentId) attachments = replaceImageAttachment(attachments, target, saved, previewUrl);
        else if (target.path) editor?.replaceImagePath(target.path, saved.path);
      }}
    />
  {/if}
</footer>
