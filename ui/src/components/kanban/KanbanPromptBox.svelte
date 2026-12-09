<script lang="ts">
  import { onDestroy } from "svelte";
  import { addAttachments, mentionEntries, type PickedFile } from "../../lib/composer/attachments";
  import { pullRequestMention, resolveMention } from "../../lib/composer/context-mentions";
  import { findMentionTrigger } from "../../lib/composer/mention-query";
  import type { MentionSpan } from "../../lib/composer/prompt-document";
  import type { Attachment, MentionItem } from "../../lib/composer/types";
  import { VoiceInput } from "../../lib/composer/voice-input.svelte";
  import { describeDroppedFiles, pasteImage, pickAttachments } from "../../lib/desktop";
  import { t } from "../../lib/i18n.svelte";
  import { REASONING_LABELS } from "../../lib/settings-utils";
  import { themeState } from "../../lib/theme.svelte";
  import { toast } from "../../lib/toast.svelte";
  import type { ProviderInfo, ReasoningChoice, ReasoningEffort } from "../../lib/types";
  import AttachmentStrip from "../composer/AttachmentStrip.svelte";
  import ComposerSelect from "../composer/ComposerSelect.svelte";
  import MentionMenu from "../composer/MentionMenu.svelte";
  import PromptEditor from "../composer/PromptEditor.svelte";
  import VoiceGlow from "../composer/VoiceGlow.svelte";
  import Icon from "../Icon.svelte";
  import ModelPicker from "../ModelPicker.svelte";
  import MorphIcon from "../MorphIcon.svelte";
  import PrismEffortControl from "../themes/PrismEffortControl.svelte";

  interface Props {
    value: string;
    mentions: MentionSpan[];
    attachmentPaths: string[];
    providers: ProviderInfo[];
    provider: string;
    model: string;
    reasoning: ReasoningChoice;
    variant: string | undefined;
    files: string[];
    contexts: MentionItem[];
    placeholder: string;
    onRequestFiles: () => void;
    onModelSelect: (provider: string, model: string) => void;
    onReasoningChange: (value: ReasoningChoice) => void;
    onVariantChange: (value: string | undefined) => void;
  }

  let {
    value = $bindable(),
    mentions = $bindable(),
    attachmentPaths = $bindable(),
    providers,
    provider,
    model,
    reasoning,
    variant,
    files,
    contexts,
    placeholder,
    onRequestFiles,
    onModelSelect,
    onReasoningChange,
    onVariantChange,
  }: Props = $props();

  const uid = $props.id();
  let editor = $state<PromptEditor>();
  let mentionOpen = $state(false);
  let mentionQuery = $state("");
  let mentionStart = 0;
  let dropActive = $state(false);
  let attachments = $state<Attachment[]>([]);

  function fileNameOf(path: string): string {
    const slash = Math.max(path.lastIndexOf("/"), path.lastIndexOf("\\"));
    return slash >= 0 ? path.slice(slash + 1) : path;
  }

  $effect(() => {
    const known = new Set(attachments.map((a) => a.path));
    if (
      attachments.length !== attachmentPaths.length ||
      attachmentPaths.some((p) => !known.has(p))
    ) {
      attachments = attachmentPaths.map((path) => ({
        id: path,
        path,
        name: fileNameOf(path),
        size: 0,
        kind: "file",
      }));
    }
  });

  const voice = new VoiceInput({
    text: () => value,
    caret: () => (editor?.hasFocus() ? editor.caret() : null),
    apply: (next, caret) => {
      editor?.applyText(next, caret);
    },
  });

  onDestroy(() => voice.dispose());

  const mentionItems = $derived([
    ...pullRequestMention(mentionQuery),
    ...contexts,
    ...mentionEntries(files),
  ]);
  const activeModel = $derived(providers.find((entry) => entry.id === provider)?.models[model]);
  const toggle = $derived(activeModel?.reasoningMode === "toggle");
  const levels = $derived<ReasoningEffort[]>(
    toggle
      ? ["none"]
      : activeModel?.reasoningLevels && activeModel.reasoningLevels.length > 0
        ? activeModel.reasoningLevels
        : ["low", "medium", "high"],
  );
  const hasReasoning = $derived(activeModel?.reasoning !== false && Boolean(model));
  const variants = $derived(activeModel?.variants ? Object.entries(activeModel.variants) : []);
  const currentReasoning = $derived(
    reasoning !== "auto" && levels.includes(reasoning) ? reasoning : "auto",
  );
  const reasoningOptions = $derived([
    { value: "auto", label: t("auto") },
    ...levels.map((level) => ({ value: level, label: REASONING_LABELS[level] ?? level })),
  ]);
  const variantOptions = $derived([
    { value: "", label: t("Default variant") },
    ...variants.map(([id, entry]) => ({ value: id, label: entry.name ?? id })),
  ]);

  function attachPicked(picked: PickedFile[]): void {
    const images = picked.filter((f) => f.kind === "image");
    const rest = picked.filter((f) => f.kind !== "image");
    if (images.length > 0) {
      editor?.insertImages(
        images.map((f) => ({ path: f.path, kind: "image" as const, label: f.name })),
      );
    }
    if (rest.length > 0) {
      attachments = addAttachments(attachments, rest);
      attachmentPaths = attachments
        .map((a) => a.path)
        .filter((p): p is string => Boolean(p));
    }
  }

  async function onAttach(): Promise<void> {
    attachPicked(await pickAttachments());
  }

  function removeAttachment(id: string): void {
    attachments = attachments.filter((a) => a.id !== id);
    attachmentPaths = attachments.map((a) => a.path).filter((p): p is string => Boolean(p));
  }

  function closeMention(): void {
    mentionOpen = false;
    mentionQuery = "";
  }

  function updateMention(): void {
    if (!editor) return;
    const match = findMentionTrigger(value, editor.caret(), mentions);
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
    const source = value;
    try {
      const resolved = await resolveMention(item);
      if (mentionOpen && source === value && start === mentionStart) {
        editor?.insertMention(start, resolved);
      }
      closeMention();
    } catch (error) {
      toast.error(error instanceof Error ? error.message : String(error));
    }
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
    const { accepted, missing } = await describeDroppedFiles(dropped);
    attachPicked(accepted);
    if (missing > 0) {
      toast.error(t("Some files could not be read. Attach them using the paperclip."));
    }
  }

  async function onPaste(event: ClipboardEvent): Promise<void> {
    const pasted = [...(event.clipboardData?.files ?? [])];
    const hasImage = [...(event.clipboardData?.items ?? [])].some((item) =>
      item.type.startsWith("image/"),
    );
    if (pasted.length === 0 && !hasImage) return;
    event.preventDefault();
    const { accepted } = await describeDroppedFiles(pasted);
    if (accepted.length > 0) {
      attachPicked(accepted);
      return;
    }
    const image = await pasteImage();
    if (image) attachPicked([image]);
    else if (hasImage) toast.error(t("Clipboard image format is not supported."));
  }

  function onKeydown(event: KeyboardEvent): void {
    if (event.key === "Escape") {
      if (voice.active) {
        event.preventDefault();
        event.stopPropagation();
        voice.cancel();
      } else if (mentionOpen) {
        event.preventDefault();
        event.stopPropagation();
        closeMention();
      }
    }
  }
</script>

<div class="kb-composer" class:is-dropping={dropActive}>
  {#if voice.active}
    <VoiceGlow stream={voice.stream} processing={voice.state === "processing"} />
  {/if}
  {#if dropActive}
    <span class="kb-drop-hint">{t("Drop files to attach")}</span>
  {/if}
  {#if attachments.length > 0}
    <AttachmentStrip {attachments} onRemove={removeAttachment} />
  {/if}
  <PromptEditor
    id={`kb-prompt-${uid}`}
    bind:this={editor}
    bind:value
    bind:mentions
    {placeholder}
    menu={mentionOpen ? "mention" : undefined}
    oninput={updateMention}
    onselection={updateMention}
    onkeydown={onKeydown}
    onpaste={(event) =>
      void onPaste(event).catch((error) =>
        toast.error(error instanceof Error ? error.message : String(error)),
      )}
    ondragover={onDragOver}
    ondragleave={() => (dropActive = false)}
    ondrop={(event) => void onDrop(event)}
  />
  {#if mentionOpen}
    <MentionMenu
      id={`kb-mention-${uid}`}
      items={mentionItems}
      query={mentionQuery}
      limit={6}
      onSelect={selectMention}
      onClose={closeMention}
    />
  {/if}
  <div class="kb-composer-bar">
    <div class="kb-composer-left">
      <button
        class="kb-composer-icon"
        type="button"
        aria-label={t("Attach files")}
        data-tooltip={t("Attach files, folders, images, or PDFs")}
        onclick={() => void onAttach()}
      >
        <Icon name={themeState.current === "obsidian-prism" ? "plus" : "attachment"} size={14} />
      </button>
      <ModelPicker {providers} {provider} {model} onSelect={onModelSelect} />
      {#if variants.length > 0}
        <ComposerSelect
          label={t("Model variant")}
          value={variant ?? ""}
          options={variantOptions}
          onChange={(next) => onVariantChange(next || undefined)}
        />
      {/if}
      {#if hasReasoning}
        {#if themeState.current === "obsidian-prism"}
          <PrismEffortControl
            label={t("Model reasoning level")}
            value={currentReasoning}
            options={reasoningOptions}
            onchange={(next) => onReasoningChange(next as ReasoningChoice)}
          />
        {:else}
          <ComposerSelect
            label={t("Model reasoning level")}
            value={currentReasoning}
            options={reasoningOptions}
            onChange={(next) => onReasoningChange(next as ReasoningChoice)}
          />
        {/if}
      {/if}
    </div>
    <div class="kb-composer-right">
      {#if voice.active}
        <button
          class="kb-composer-icon"
          type="button"
          aria-label={t("Cancel")}
          data-tooltip={t("Cancel voice input (Escape)")}
          onclick={() => voice.cancel()}
        >
          <Icon name="x" size={14} />
        </button>
      {/if}
      <button
        class="kb-composer-icon"
        class:is-listening={voice.state === "listening"}
        type="button"
        aria-label={voice.state === "listening" ? t("Stop voice input") : t("Voice input")}
        aria-pressed={voice.state === "listening"}
        data-tooltip={voice.supported ? t("Voice input") : t("Audio recording is unavailable. Check microphone access.")}
        disabled={!voice.supported || voice.state === "requesting" || voice.state === "processing"}
        onclick={() => (voice.state === "listening" ? voice.stop() : voice.start())}
      >
        <MorphIcon name={voice.state === "listening" ? "stop" : "mic"} size={14} />
      </button>
    </div>
  </div>
</div>
