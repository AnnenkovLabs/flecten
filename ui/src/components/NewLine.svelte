<script lang="ts">
  import { fade } from "svelte/transition";
  import { t } from "../lib/i18n.svelte";
  import { prefersReducedMotion } from "../lib/motion";
</script>

<!-- No height of its own: it sits in the gap above a row, so it never moves the text. -->
<div class="new-line" role="separator" aria-label={t("New messages")} aria-live="off" out:fade={{ duration: prefersReducedMotion() ? 0 : 240 }}>
  <span aria-hidden="true">{t("Unread divider")}</span>
</div>

<style>
  .new-line {
    position: absolute;
    inset-inline: 0;
    top: 0;
    z-index: 1;
    display: flex;
    align-items: center;
    gap: 8px;
    height: 12px;
    color: var(--new-line, var(--primary));
    font-size: 11px;
    font-weight: 600;
    line-height: 12px;
    pointer-events: none;
    user-select: none;
  }

  .new-line::before {
    content: "";
    flex: 1;
    height: 1px;
    background: currentColor;
    opacity: 0.55;
  }
</style>
