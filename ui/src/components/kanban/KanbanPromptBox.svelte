<script lang="ts">
  import { onDestroy, onMount } from "svelte";
  import { addAttachments, mentionEntries, type PickedFile } from "../../lib/composer/attachments";
  import { pullRequestMention, resolveMention } from "../../lib/composer/context-mentions";
  import { imageMentions } from "../../lib/composer/images";
  import { findMentionTrigger } from "../../lib/composer/mention-query";
  import type { MentionSpan } from "../../lib/composer/prompt-document";
  import type { Attachment, MentionItem } from "../../lib/composer/types";
  import { VoiceInput } from "../../lib/composer/voice-input.svelte";
  import VoiceRetry from "../composer/VoiceRetry.svelte";
  import { describeDroppedFiles, pasteImage, pickAttachments } from "../../lib/desktop";
  import { t } from "../../lib/i18n.svelte";
  import { themeState } from "../../lib/theme.svelte";
  import { toast } from "../../lib/toast.svelte";
  import type { ProviderInfo, ReasoningChoice } from "../../lib/types";
  import { type DropPoint, fileDrop, takeDrops } from "../../lib/composer/file-drop.svelte";
  import { IncomingFiles, mentionedImages, repeatedPaths } from "../../lib/composer/incoming.svelte";
  import DropVeil from "../composer/DropVeil.svelte";
  import AttachmentStrip from "../composer/AttachmentStrip.svelte";
  import MentionMenu from "../composer/MentionMenu.svelte";
  import PromptEditor from "../composer/PromptEditor.svelte";
  import VoiceGlow from "../composer/VoiceGlow.svelte";
  import Icon from "../Icon.svelte";
  import ModelPicker from "../ModelPicker.svelte";
  import MorphIcon from "../MorphIcon.svelte";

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
  let attachments = $state<Attachment[]>([]);
  let box: HTMLElement;
  let repeated = $state.raw<string[]>([]);
  const incoming = new IncomingFiles();
  const cards = $derived([...mentionedImages(mentions), ...attachments, ...incoming.of("")]);
  const taker = { chat: undefined, box: () => box, take: dropFiles };
  onMount(() => takeDrops(taker));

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

  const voice = new VoiceInput({ insert: (transcript) => editor?.insertDictation(transcript) });

  onDestroy(() => voice.dispose());

  const mentionItems = $derived([
    ...pullRequestMention(mentionQuery),
    ...contexts,
    ...mentionEntries(files),
  ]);
  function attachPicked(picked: PickedFile[]): void {
    repeated = repeatedPaths(picked, attachments, mentions);
    editor?.insertImages(imageMentions(picked, mentions));
    const rest = picked.filter((f) => f.kind !== "image");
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

  function removeAttachment({ id, path }: Attachment): void {
    if (path && mentions.some((entry) => entry.kind === "image" && entry.path === path)) {
      editor?.removeImage(path);
      return;
    }
    attachments = attachments.filter((a) => a.id !== id);
    attachmentPaths = attachments.map((a) => a.path).filter((p): p is string => Boolean(p));
  }

  function closeMention(): void {
    mentionOpen = false;
    mentionQuery = "";
  }

  function updateMention(): void {
    if (!editor) return;
    const before = editor.before();
    const match = findMentionTrigger(before, before.length, []);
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

  function dropFiles(dropped: File[], at: DropPoint): void {
    editor?.caretAt(at);
    void incoming.receive("", dropped, (_task, files) => attachPicked(files));
  }

  async function onPaste(event: ClipboardEvent): Promise<void> {
    const pasted = [...(event.clipboardData?.files ?? [])];
    const hasImage = [...(event.clipboardData?.items ?? [])].some((item) =>
      item.type.startsWith("image/"),
    );
    if (pasted.length === 0 && !hasImage) return;
    event.preventDefault();
    const { accepted: read, unsent } = await describeDroppedFiles(pasted);
    const accepted = read.filter((file) => file !== undefined);
    if (accepted.length > 0 || unsent > 0) {
      attachPicked(accepted);
      return;
    }
    const image = await pasteImage();
    if (image) attachPicked(image);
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

<div class="kb-composer" bind:this={box}>
  {#if voice.active}
    <VoiceGlow stream={voice.stream} processing={voice.state === "processing"} />
  {/if}
  <VoiceRetry {voice} />
  {#if fileDrop.target === taker}<DropVeil {box} />{/if}
  {#if cards.length > 0}
    <AttachmentStrip attachments={cards} {repeated} onRemove={removeAttachment} />
  {/if}
  <PromptEditor
    id={`kb-prompt-${uid}`}
    bind:this={editor}
    bind:value
    bind:mentions
    {placeholder}
    dictation={voice.live}
    menu={mentionOpen ? "mention" : undefined}
    oninput={updateMention}
    onselection={updateMention}
    onkeydown={onKeydown}
    onpaste={(event) =>
      void onPaste(event).catch((error) =>
        toast.error(error instanceof Error ? error.message : String(error)),
      )}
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
      <ModelPicker {providers} {provider} {model} {reasoning} {variant} onSelect={onModelSelect}
        {onReasoningChange} {onVariantChange} />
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
