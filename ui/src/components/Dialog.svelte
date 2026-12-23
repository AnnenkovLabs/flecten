<script lang="ts">
  import { phone } from "../lib/phone.svelte";
  import Icon from "./Icon.svelte";
  import { t } from "../lib/i18n.svelte";
  import { modal } from "../lib/modal";
  import { overlayPresence } from "../lib/overlay-presence";
  import type { Snippet } from "svelte";
  import "./settings-surface.css";

  interface Props {
    title: string;
    description?: string;
    onDismiss: () => void;
    children?: Snippet;
    actions: Snippet;
  }

  let { title, description, onDismiss, children, actions }: Props = $props();
  const id = $props.id();
</script>

<dialog
  class="dialog st-dialog"
  use:modal
  transition:overlayPresence|global
  aria-labelledby={`${id}-title`}
  aria-describedby={description ? `${id}-description` : undefined}
  oncancel={(event) => {
    event.preventDefault();
    onDismiss();
  }}
>
  <h2 id={`${id}-title`}>{#if phone.current}<button aria-label={t("Back")} onclick={onDismiss}><Icon name="back" size={20} /></button>{/if}{title}</h2>
  {#if description}<p id={`${id}-description`} class="description">{description}</p>{/if}
  {#if children}<div class="content">{@render children()}</div>{/if}
  <footer>{@render actions()}</footer>
</dialog>

<style>
  .dialog {
    width: min(520px, calc(100vw - 32px));
    max-height: calc(100dvh - 24px);
    overflow-x: hidden;
    overflow-y: auto;
    padding: 20px 22px;
    border-radius: calc(14px * var(--round));
    box-shadow:
      inset 0 0 0 1px var(--line-strong),
      0 24px 64px rgba(0, 0, 0, 0.4);
  }

  h2 {
    margin: 0;
    font-size: 18px;
    font-weight: 600;
    line-height: 1.3;
    letter-spacing: -0.01em;
    text-wrap: balance;
  }

  .description {
    margin-top: 12px;
    color: var(--text-body);
    font-size: 14px;
    line-height: 1.5;
    text-wrap: pretty;
    overflow-wrap: anywhere;
  }

  .content {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: 14px;
    margin-top: 14px;
  }

  footer {
    display: flex;
    flex-wrap: wrap;
    justify-content: flex-end;
    gap: 8px;
    margin-top: 18px;
  }
</style>
