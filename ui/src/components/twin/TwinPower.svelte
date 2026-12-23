<script lang="ts">
  import type { TwinStore } from "../../lib/twin.svelte";
  import { t } from "../../lib/i18n.svelte";

  let { twin }: { twin: TwinStore } = $props();
  const enabled = $derived(twin.enabled);
  const status = $derived(
    !twin.snapshot ? t("Loading Twin…")
      : twin.power.phase === "reviving" ? t("Twin is back with you")
      : twin.power.phase === "pleading" || twin.power.phase === "falling" ? t("Twin is saying goodbye…")
      : t("Use Twin in this project"),
  );
</script>

<div class="twin-power" data-testid="twin-power" data-phase={twin.power.phase}>
  <div class="power-copy">
    <strong aria-live="polite">{status}</strong>
    <p>{enabled ? t("Represents you while you work.") : t("Your character stays saved. Turn Twin on whenever you want.")}</p>
  </div>
  <button class="power-switch" type="button" role="switch" aria-checked={enabled}
    aria-label={t("Use Twin in this project")} disabled={(twin.busy && !twin.configuring) || !twin.snapshot}
    onclick={() => twin.configure(!enabled)}>
    <span class="power-track" aria-hidden="true"><span class="power-knob"></span></span>
    <span class="power-label">{enabled ? t("On") : t("Off")}</span>
  </button>
</div>

<style>
  .twin-power { display: flex; align-items: center; justify-content: space-between; gap: 16px; margin: 0 var(--twin-gutter) 12px; padding: 12px 16px; border-radius: calc(12px * var(--round)); background: var(--surface); box-shadow: inset 0 1px 0 var(--line); }
  .power-copy { min-width: 0; }
  strong { display: block; font-size: 14px; font-weight: 600; line-height: 1.4; }
  p { margin: 2px 0 0; font-size: 12px; color: var(--text-2); line-height: 1.5; text-wrap: pretty; }
  .power-switch { display: flex; flex: none; align-items: center; gap: 10px; min-width: 104px; min-height: 44px; padding: 4px 8px; border: 0; background: transparent; border-radius: calc(8px * var(--round)); color: var(--text); }
  .power-track { position: relative; display: block; flex: none; width: 48px; height: 28px; border-radius: calc(24px * var(--round)); background: var(--raised); box-shadow: inset 0 0 0 1px var(--line-strong); transition: background-color 150ms; }
  .power-knob { position: absolute; top: 4px; left: 4px; width: 20px; height: 20px; border-radius: 50%; background: var(--text-2); box-shadow: 0 1px 2px color-mix(in srgb, var(--sidebar) 70%, transparent); transition: transform 180ms var(--ease), background-color 150ms; }
  .power-switch[aria-checked="true"] .power-track { background: var(--primary); }
  .power-switch[aria-checked="true"] .power-knob { transform: translateX(20px); background: var(--on-primary); }
  .power-label { min-width: 4ch; text-align: start; font-size: 13px; font-weight: 500; }
  .power-switch:hover:not(:disabled) { background: var(--raised-hover); }
  .power-switch:disabled { opacity: .5; cursor: default; }
  .power-switch:focus-visible { outline: 2px solid var(--primary); outline-offset: 4px; }
  @container (max-width: 480px) { .twin-power { padding: 10px 12px; gap: 8px; } }
  @media (prefers-reduced-motion: reduce) { .power-track, .power-knob { transition: none; } }
</style>
