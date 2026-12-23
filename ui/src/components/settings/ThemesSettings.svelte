<script lang="ts">
  import { DEFAULT_THEME, type ThemeId } from "../../../../shared/theme";
  import { t } from "../../lib/i18n.svelte";
  import { radioKeydown } from "../../lib/settings/navigation";
  import { trackUiAction } from "../../lib/telemetry";
  import {
    hasCustomThemeColors,
    resetThemeColors,
    setPrismOption,
    setSimpleLook,
    setTheme,
    themeState,
  } from "../../lib/theme.svelte";
  import Icon from "../Icon.svelte";
  import ThemePicker from "../ThemePicker.svelte";
  import ThemeColorsCard from "./ThemeColorsCard.svelte";

  const isCustom = $derived(
    themeState.current !== DEFAULT_THEME || themeState.simple || hasCustomThemeColors(themeState.current),
  );

  function selectTheme(next: ThemeId, from?: Element): void {
    if (setTheme(next, { from })) trackUiAction("theme_changed");
  }

  function resetToDefault(from: Element): void {
    resetThemeColors(themeState.current);
    resetThemeColors(DEFAULT_THEME);
    setSimpleLook(false);
    selectTheme(DEFAULT_THEME, from);
  }
</script>

<section class="settings-section themes-settings" aria-labelledby="settings-themes">
  <div class="themes-head">
    <h2 id="settings-themes">{t("Themes")}</h2>
    <button
      class="st-btn st-btn--quiet st-btn--sm"
      type="button"
      disabled={!isCustom}
      onclick={(event) => resetToDefault(event.currentTarget)}
    >
      <Icon name="refresh" size={14} />
      {t("Reset to default")}
    </button>
  </div>
  <p class="st-section-description">
    {t("Change the workspace layout, spacing, typography, and colors as a complete redesign. Applies immediately.")}
  </p>

  <ThemePicker value={themeState.current} onchange={selectTheme} />

  <div class="st-card">
    <div class="st-row">
      <div class="st-row-copy">
        <span class="st-row-title" id="interface-style">{t("Interface style")}</span>
        <span class="st-row-desc">{t("Simplified removes frames and dividers. Works with every theme.")}</span>
      </div>
      <div class="st-row-control">
        <div class="style-switch" role="radiogroup" aria-labelledby="interface-style">
          {#each [{ simple: false, label: t("Standard") }, { simple: true, label: t("Simplified") }] as option (option.simple)}
            <button
              type="button"
              role="radio"
              aria-checked={themeState.simple === option.simple}
              tabindex={themeState.simple === option.simple ? 0 : -1}
              onclick={() => setSimpleLook(option.simple)}
              onkeydown={radioKeydown}
            >{option.label}</button>
          {/each}
        </div>
      </div>
    </div>
  </div>

  <ThemeColorsCard />

  {#if themeState.current === "obsidian-prism"}
    <div class="st-group">
      <h3 class="st-group-title">{t("Obsidian Prism options")}</h3>
      <div class="st-card">
        <label class="st-switch st-row">
          <span class="st-switch-copy">
            <strong>{t("Pixel companions")}</strong>
            <span>{t("Show interactive Clawd and Octo pixel mascots perched above the composer.")}</span>
          </span>
          <input
            type="checkbox"
            checked={themeState.prism.companions}
            onchange={(event) => setPrismOption("companions", event.currentTarget.checked)}
          />
          <span class="st-switch-track" aria-hidden="true"></span>
        </label>
        <label class="st-switch st-row">
          <span class="st-switch-copy">
            <strong>{t("Optical shaders")}</strong>
            <span>{t("Interactive glyph-ripple horizon on the start screen and prismatic rim around the composer.")}</span>
          </span>
          <input
            type="checkbox"
            checked={themeState.prism.shaders}
            onchange={(event) => setPrismOption("shaders", event.currentTarget.checked)}
          />
          <span class="st-switch-track" aria-hidden="true"></span>
        </label>
      </div>
    </div>
  {/if}
</section>

<style>
  .themes-head {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-3);
  }

  .themes-head h2 {
    font-size: 20px;
    font-weight: 600;
    letter-spacing: -0.02em;
    line-height: 1.2;
    text-wrap: balance;
  }
</style>
