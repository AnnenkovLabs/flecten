<script lang="ts">
  import { onMount } from "svelte";
  import { t } from "../../lib/i18n.svelte";
  import EmojiPicker from "./EmojiPicker.svelte";
  import KindIcon from "./KindIcon.svelte";

  /** The icon and title of a page or a board. The title commits on blur and on Enter. */
  let {icon, title, kind = "page", type, onIcon, onTitle, onEnter, maxlength = 200, readonly = false, autofocus = false}: {
    icon: string; title: string; kind?: "page" | "folder" | "board"; type?: string | undefined;
    onIcon: (icon: string) => void; onTitle: (title: string) => void;
    onEnter?: () => void; maxlength?: number; readonly?: boolean; autofocus?: boolean;
  } = $props();
  let field: HTMLTextAreaElement;
  let picker = $state<HTMLElement>();
  const oneLine = (value: string) => value.split("\r").join("").split("\n").join(" ").trim();
  export function value() { return oneLine(field.value); }
  function keydown(event: KeyboardEvent) {
    if (event.key !== "Enter" || event.isComposing) return;
    event.preventDefault();
    if (onEnter) onEnter();
    else field.blur();
  }
  onMount(() => { if (autofocus) { field.focus(); field.select(); } });
</script>

<div class="heading">
  <button type="button" class="hero" disabled={readonly} aria-label={t("Change icon")} aria-haspopup="dialog"
    data-tooltip={readonly ? undefined : t("Change icon")} onclick={e => picker = e.currentTarget}>
    <KindIcon entry={{kind, type, icon}} size="hero"/>
  </button>
  <textarea rows="1" data-at-title bind:this={field} aria-label={t("Title")} placeholder={t("Untitled")} {maxlength} {readonly}
    value={title} onkeydown={keydown} onchange={e => onTitle(oneLine(e.currentTarget.value))}></textarea>
</div>
{#if picker}
  <EmojiPicker anchor={picker} current={icon} choose={onIcon} onClose={() => picker = undefined} />
{/if}

<style>
  .heading { min-width: 0; }
  .hero { display: block; border-radius: calc(14px * var(--round)); box-shadow: 0 0 0 0 transparent; transition: box-shadow 120ms; }
  .hero:hover:not(:disabled) { box-shadow: 0 0 0 1px var(--line-strong), 0 0 0 4px var(--raised); }
  .hero:active:not(:disabled) { transform: scale(0.96); }
  textarea { display: block; width: 100%; margin-top: 8px; field-sizing: content; resize: none; overflow: hidden; padding: 2px 0 6px; border: 0; outline: 0; background: none; color: var(--text); font: 700 36px/1.2 var(--font); letter-spacing: -0.02em; text-wrap: balance; caret-color: var(--primary); }
  textarea::placeholder { color: color-mix(in srgb, var(--muted) 45%, transparent); }
  @media (width < 720px) { textarea { font-size: 30px; } }
  @media (prefers-reduced-motion: reduce) { .hero { transition: none; } }
</style>
