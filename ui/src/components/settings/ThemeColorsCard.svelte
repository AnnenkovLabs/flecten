<script lang="ts">
  import {
    THEME_COLOR_PRESETS,
    THEME_COLOR_SWATCHES,
    THEME_DEFAULT_COLORS,
    type ThemeColorSlot,
  } from "../../../../shared/theme";
  import { t } from "../../lib/i18n.svelte";
  import {
    hasCustomThemeColors,
    resetThemeColor,
    resetThemeColors,
    setThemeColor,
    setThemePalette,
    themeColorOverrides,
    themeColorValue,
    themeState,
  } from "../../lib/theme.svelte";
  import ColorPicker from "../controls/ColorPicker.svelte";
  import Icon from "../Icon.svelte";
  import SettingsRow from "./SettingsRow.svelte";

  const overrides = $derived(themeColorOverrides(themeState.current));
  const hasCustom = $derived(hasCustomThemeColors(themeState.current));
  const currentBg = $derived(themeColorValue("bg", themeState.current));

  const presetLabels = $derived<Record<string, string>>({
    iris: t("Iris"),
    cobalt: t("Cobalt"),
    emerald: t("Emerald"),
    amber: t("Amber"),
    rose: t("Rose"),
    cyan: t("Cyan"),
    monochrome: t("Monochrome"),
    dark: t("Dark"),
    daylight: t("Daylight"),
  });

  const rows = $derived<
    Array<{
      slot: ThemeColorSlot;
      title: string;
      description: string;
      contrastAgainst?: string | undefined;
    }>
  >([
    {
      slot: "primary",
      title: t("Accent"),
      description: t("Primary buttons, focus rings, and active indicators."),
      contrastAgainst: currentBg,
    },
    {
      slot: "bg",
      title: t("Background"),
      description: t("Main workspace and conversation canvas."),
    },
    {
      slot: "surface",
      title: t("Surface"),
      description: t("Cards, composer, and grouped controls."),
    },
    {
      slot: "sidebar",
      title: t("Sidebar"),
      description: t("Navigation rail and window frame."),
    },
    {
      slot: "text",
      title: t("Primary text"),
      description: t("Headings and primary reading copy."),
      contrastAgainst: currentBg,
    },
  ]);

  function isPresetActive(colors: Partial<Record<ThemeColorSlot, string>>): boolean {
    const slots: ThemeColorSlot[] = ["primary", "bg", "surface", "sidebar", "text"];
    return slots.every((slot) => {
      const target = colors[slot] ?? THEME_DEFAULT_COLORS[themeState.current][slot];
      return themeColorValue(slot, themeState.current) === target;
    });
  }
</script>

<div class="st-group theme-colors">
  <div class="theme-colors-head">
    <div class="theme-colors-copy">
      <h3 class="st-group-title">{t("Colors")}</h3>
      <p class="st-group-note">
        {t("Customize the palette for the active theme. Applies immediately.")}
      </p>
    </div>
    {#if hasCustom}
      <button
        class="st-btn st-btn--quiet st-btn--sm"
        type="button"
        onclick={() => resetThemeColors()}
      >
        <Icon name="refresh" size={13} />
        {t("Reset colors")}
      </button>
    {/if}
  </div>

  <div class="palette-strip" role="group" aria-label={t("Quick palettes")}>
    <button
      type="button"
      class="palette-chip"
      class:is-active={!hasCustom}
      aria-pressed={!hasCustom}
      onclick={() => resetThemeColors()}
    >
      <span class="palette-dots" aria-hidden="true">
        <i style:background={THEME_DEFAULT_COLORS[themeState.current].bg}></i>
        <i style:background={THEME_DEFAULT_COLORS[themeState.current].surface}></i>
        <i style:background={THEME_DEFAULT_COLORS[themeState.current].primary}></i>
      </span>
      <span class="palette-name">{t("Theme default")}</span>
    </button>

    {#each THEME_COLOR_PRESETS as preset (preset.id)}
      {@const active = hasCustom && isPresetActive(preset.colors)}
      <button
        type="button"
        class="palette-chip"
        class:is-active={active}
        aria-pressed={active}
        onclick={() => setThemePalette(preset.colors)}
      >
        <span class="palette-dots" aria-hidden="true">
          {#each preset.preview as dot, index (index)}
            <i style:background={dot}></i>
          {/each}
        </span>
        <span class="palette-name">{presetLabels[preset.id] ?? preset.id}</span>
      </button>
    {/each}
  </div>

  <div class="st-card">
    {#each rows as row (row.slot)}
      {@const current = themeColorValue(row.slot, themeState.current)}
      {@const isOverridden = Boolean(overrides[row.slot])}
      <SettingsRow title={row.title} description={row.description}>
        <div class="color-row-control">
          {#if isOverridden}
            <button
              type="button"
              class="st-icon-btn color-reset-btn"
              aria-label={t("Reset {0}", [row.title])}
              data-tooltip={t("Reset {0}", [row.title])}
              onclick={() => resetThemeColor(row.slot)}
            >
              <Icon name="refresh" size={14} />
            </button>
          {/if}
          <ColorPicker
            value={current}
            label={row.title}
            swatches={THEME_COLOR_SWATCHES[row.slot]}
            contrastAgainst={row.contrastAgainst}
            onchange={(hex) => setThemeColor(row.slot, hex)}
          />
        </div>
      </SettingsRow>
    {/each}
  </div>
</div>

<style>
  .theme-colors-head {
    display: flex;
    flex-wrap: wrap;
    align-items: flex-start;
    justify-content: space-between;
    gap: 12px;
  }

  .theme-colors-copy {
    display: grid;
    gap: 3px;
  }

  .theme-colors-copy .st-group-note {
    margin: 0;
  }

  .palette-strip {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }

  .palette-chip {
    display: inline-flex;
    align-items: center;
    gap: 7px;
    min-height: var(--control-h);
    padding: 0 10px 0 8px;
    border-radius: calc(8px * var(--round));
    background: var(--surface);
    color: var(--text-2);
    font-size: 12px;
    font-weight: 500;
    box-shadow: inset 0 0 0 1px var(--line);
    transition:
      background var(--t-touch) var(--ease),
      color var(--t-touch) var(--ease),
      box-shadow var(--t-touch) var(--ease);
  }

  .palette-chip:hover {
    background: var(--raised);
    color: var(--text);
    box-shadow: inset 0 0 0 1px var(--line-strong);
  }

  .palette-chip.is-active {
    background: color-mix(in srgb, var(--primary) 12%, var(--surface));
    color: var(--text);
    box-shadow: inset 0 0 0 1.5px color-mix(in srgb, var(--primary) 72%, transparent);
  }

  .palette-dots {
    display: inline-flex;
    align-items: center;
  }

  .palette-dots i {
    width: 11px;
    height: 11px;
    border-radius: 50%;
    box-shadow:
      0 0 0 1px rgba(0, 0, 0, 0.35),
      inset 0 0 0 1px rgba(255, 255, 255, 0.14);
  }

  .palette-dots i + i {
    margin-left: -3px;
  }

  .palette-name {
    white-space: nowrap;
  }

  .color-row-control {
    display: inline-flex;
    align-items: center;
    gap: 6px;
  }

  .color-reset-btn {
    width: 28px;
    height: 28px;
  }
</style>
