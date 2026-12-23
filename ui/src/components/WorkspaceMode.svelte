<script lang="ts">
  import { t } from "../lib/i18n.svelte";
  import Icon from "./Icon.svelte";

  let { mode, onChange }: { mode: "agent" | "ide" | "atlas" | null; onChange: (mode: "agent" | "ide" | "atlas") => void } = $props();
</script>

<div class="mode-switch" class:is-atlas={mode === "atlas"} class:is-ide={mode === "ide"} role="group" aria-label={t("Work mode")}>
  {#if mode}<span class="selection" aria-hidden="true"><span class="trail"></span><span class="pill"></span></span>{/if}
  <button type="button" aria-pressed={mode === "agent"} onclick={() => onChange("agent")}>
    <span class="mode-icon"><Icon name="brain" size={15} /></span>{t("Agent")} </button>
  <button type="button" aria-pressed={mode === "ide"} onclick={() => onChange("ide")}>
    <Icon name="terminal" size={15} />IDE
  </button>
  <button type="button" aria-pressed={mode === "atlas"} onclick={() => onChange("atlas")}>
    <span class="mode-icon atlas-mark"><Icon name="book" size={15} /></span>{t("Atlas")}
  </button>
</div>

<style>
  .mode-switch { display: flex; position: relative; padding: 3px; border-radius: calc(10px * var(--round)); background: var(--surface); box-shadow: inset 0 0 0 1px var(--line); -webkit-app-region: no-drag; }
  button { position: relative; z-index: 1; display: flex; gap: 6px; align-items: center; justify-content: center; width: 80px; height: var(--control-h); border-radius: calc(7px * var(--round)); color: var(--muted); font-size: 13px; font-weight: 600; transition: color var(--t-touch) var(--ease); }
  button:hover, button[aria-pressed="true"] { color: var(--text); }
  .mode-icon { display: grid; place-items: center; }
  .selection { position: absolute; inset: 3px; pointer-events: none; filter: url(#goo); }
  .selection span { position: absolute; top: 0; left: 0; width: calc(100% / 3); height: 100%; border-radius: calc(7px * var(--round)); background: var(--raised-hover); }
  .pill { transition: transform 180ms var(--ease); }
  .trail { transition: transform 240ms var(--ease); }
  .atlas-mark, .is-atlas button:last-child { color: color-mix(in srgb, var(--atlas) 55%, var(--text)); }
  .is-atlas .selection span { transform: translateX(200%); }
  .is-ide .selection span { transform: translateX(100%); }
  @media (max-width: 600px) {
    button { width: 66px; }
    .mode-icon, button :global(.icon) { display: none; }
  }
  @media (pointer: coarse) { .mode-switch { padding-block: 2px; } .selection { inset-block: 2px; } }
  @media (prefers-reduced-motion: reduce) { .selection span { transition: none; } }
</style>
